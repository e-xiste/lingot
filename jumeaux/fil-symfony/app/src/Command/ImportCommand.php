<?php

namespace App\Command;

use Symfony\Component\Console\Attribute\Argument;
use Symfony\Component\Console\Attribute\AsCommand;
use Symfony\Component\Console\Style\SymfonyStyle;
use Symfony\Component\DependencyInjection\Attribute\Autowire;

/**
 * Annex C: empties every table, the sessions and the pending e-mails, then
 * loads the CSV files. The files go to PostgreSQL as they are, through
 * COPY ... (FORMAT csv), in parallel processes; only users.csv passes
 * through PHP, to hash the passwords. Counters are computed in SQL, and the
 * indexes are built after the load.
 *
 * Imported passwords are hashed with argon2id at the smallest cost
 * (8 KiB, 1 pass): about 20 µs each instead of 400 ms at the production cost.
 * The first login of an imported account rehashes the password at the
 * production cost (UserProvider::upgradePassword).
 */
#[AsCommand('app:import', 'Empties the data and loads users.csv, posts.csv, follows.csv and likes.csv')]
final class ImportCommand
{
    public function __construct(
        #[Autowire('%env(resolve:DATABASE_URL)%')] private readonly string $databaseUrl,
        #[Autowire('%kernel.project_dir%')] private readonly string $projectDir,
    ) {
    }

    public function __invoke(SymfonyStyle $io, #[Argument('Folder of the CSV files')] string $dir): int
    {
        $t0 = microtime(true);
        $step = static function (string $what) use ($io, &$t0) {
            $io->writeln(\sprintf('%6.1f s  %s', microtime(true) - $t0, $what));
        };
        foreach (['users', 'posts', 'follows', 'likes'] as $f) {
            if (!is_readable("$dir/$f.csv")) {
                $io->error("Missing $dir/$f.csv");

                return 1;
            }
        }
        [$tables, $indexes] = $this->schema();

        $this->clearSessions();
        $db = $this->connect();
        $this->exec($db, 'DROP TABLE IF EXISTS users, posts, follows, likes, notifications, api_tokens, users_raw, posts_raw, messenger_messages CASCADE');
        $this->exec($db, $tables);
        $this->exec($db, 'CREATE UNLOGGED TABLE users_raw (id bigint, email text, password text, handle text, name text)');
        $this->exec($db, 'CREATE UNLOGGED TABLE posts_raw (id bigint, author_id bigint, reply_to bigint, body text, created_at timestamptz)');
        $step('schema created, sessions removed');

        // TRUNCATE in the loading transaction: with wal_level=minimal the
        // COPY then writes no WAL, and FREEZE spares a later vacuum.
        $this->parallel([
            fn () => $this->copyUsers("$dir/users.csv"),
            fn () => $this->copyFile('posts_raw (id, author_id, reply_to, body, created_at)', "$dir/posts.csv"),
            fn () => $this->copyFile('follows (follower_id, followee_id, created_at)', "$dir/follows.csv"),
            fn () => $this->copyFile('likes (user_id, post_id, created_at)', "$dir/likes.csv"),
        ]);
        $step('CSV files copied');

        $this->exec($db, <<<'SQL'
            BEGIN;
            TRUNCATE users, posts;
            INSERT INTO users (id, email, email_lc, password, handle, name, post_count, follower_count, following_count)
            SELECT r.id, r.email, lower(r.email), r.password, r.handle, r.name,
                   coalesce(pc.n, 0), coalesce(fr.n, 0), coalesce(fg.n, 0)
            FROM users_raw r
            LEFT JOIN (SELECT author_id, count(*) AS n FROM posts_raw GROUP BY author_id) pc ON pc.author_id = r.id
            LEFT JOIN (SELECT followee_id, count(*) AS n FROM follows GROUP BY followee_id) fr ON fr.followee_id = r.id
            LEFT JOIN (SELECT follower_id, count(*) AS n FROM follows GROUP BY follower_id) fg ON fg.follower_id = r.id;
            INSERT INTO posts (id, author_id, reply_to, body, created_at, like_count, reply_count)
            SELECT p.id, p.author_id, p.reply_to, p.body, p.created_at, coalesce(l.n, 0), coalesce(r.n, 0)
            FROM posts_raw p
            LEFT JOIN (SELECT post_id, count(*) AS n FROM likes GROUP BY post_id) l ON l.post_id = p.id
            LEFT JOIN (SELECT reply_to, count(*) AS n FROM posts_raw WHERE reply_to IS NOT NULL GROUP BY reply_to) r ON r.reply_to = p.id;
            COMMIT;
            DROP TABLE users_raw, posts_raw;
            SQL);
        $step('users and posts built with their counters');

        // One index per process, longest first.
        $queue = $indexes;
        $jobs = [];
        for ($i = 0; $i < 4; ++$i) {
            $jobs[] = function () use (&$queue, $i) {
                $db = $this->connect();
                foreach ($queue as $k => $sql) {
                    if ($k % 4 === $i) {
                        $this->exec($db, $sql);
                    }
                }
            };
        }
        $this->parallel($jobs);
        $this->exec($db, <<<'SQL'
            ALTER TABLE users ADD PRIMARY KEY USING INDEX users_pkey;
            ALTER TABLE posts ADD PRIMARY KEY USING INDEX posts_pkey;
            ALTER TABLE follows ADD PRIMARY KEY USING INDEX follows_pkey;
            ALTER TABLE likes ADD PRIMARY KEY USING INDEX likes_pkey;
            SELECT setval(pg_get_serial_sequence('users', 'id'), coalesce((SELECT max(id) FROM users), 0) + 1, false);
            SELECT setval(pg_get_serial_sequence('posts', 'id'), coalesce((SELECT max(id) FROM posts), 0) + 1, false);
            SELECT setval(pg_get_serial_sequence('follows', 'id'), coalesce((SELECT max(id) FROM follows), 0) + 1, false);
            SQL);
        // VACUUM fills the visibility map, which index-only scans need (feed).
        $this->parallel(array_map(fn ($t) => fn () => $this->exec($this->connect(), "VACUUM ANALYZE $t"), ['posts', 'follows', 'likes', 'users']));
        $step('indexes built, sequences moved, tables vacuumed and analyzed');

        return 0;
    }

    /** @return array{0: string, 1: list<string>} */
    private function schema(): array
    {
        $sql = file_get_contents($this->projectDir.'/sql/schema.sql');
        [, $tables, $indexes] = preg_split('/^-- @(?:tables|indexes)$/m', $sql);
        // Primary keys are built as plain unique indexes, in parallel, then attached.
        $indexes = preg_replace('/^ALTER TABLE (\w+) ADD PRIMARY KEY \((.+)\);$/m', 'CREATE UNIQUE INDEX $1_pkey ON $1 ($2);', $indexes);
        $list = array_values(array_filter(array_map('trim', explode(";\n", $indexes))));
        // Biggest tables first, so that the four processes end together.
        $weight = static fn (string $s) => match (true) {
            str_contains($s, ' follows ') => 3, str_contains($s, ' likes ') => 2, str_contains($s, ' posts ') => 2, default => 1,
        };
        usort($list, static fn ($a, $b) => $weight($b) <=> $weight($a));

        return [$tables, $list];
    }

    private function clearSessions(): void
    {
        foreach (glob($this->projectDir.'/var/sessions/{sess_,.tmp_}*', \GLOB_BRACE) ?: [] as $f) {
            @unlink($f);
        }
    }

    private function connect(): \PgSql\Connection
    {
        $u = parse_url($this->databaseUrl);
        parse_str($u['query'] ?? '', $query);
        $u['host'] = $query['host'] ?? $u['host'];
        $dsn = \sprintf("host=%s port=%d dbname=%s user=%s password='%s'",
            $u['host'], $u['port'] ?? 5432, ltrim($u['path'], '/'), urldecode($u['user']), addcslashes(urldecode($u['pass'] ?? ''), "'\\"));
        $db = pg_connect($dsn, \PGSQL_CONNECT_FORCE_NEW);
        $this->exec($db, "SET maintenance_work_mem = '1GB'; SET synchronous_commit = off");

        return $db;
    }

    private function exec(\PgSql\Connection $db, string $sql): void
    {
        if (false === @pg_query($db, $sql)) {
            throw new \RuntimeException(pg_last_error($db));
        }
    }

    private function copyFile(string $target, string $file): void
    {
        $db = $this->connect();
        $table = strtok($target, ' ');
        $this->exec($db, "BEGIN; TRUNCATE $table");
        $this->exec($db, "COPY $target FROM STDIN WITH (FORMAT csv, HEADER true, FREEZE true)");
        $in = fopen($file, 'r');
        while (!feof($in)) {
            $chunk = fread($in, 1 << 20);
            if ('' !== $chunk && false !== $chunk) {
                pg_put_line($db, $chunk);
            }
        }
        fclose($in);
        $this->endCopy($db);
        $this->exec($db, 'COMMIT');
    }

    private function copyUsers(string $file): void
    {
        $db = $this->connect();
        $this->exec($db, 'BEGIN; TRUNCATE users_raw');
        $this->exec($db, 'COPY users_raw (id, email, password, handle, name) FROM STDIN WITH (FORMAT csv, FREEZE true)');
        $in = fopen($file, 'r');
        $header = fgetcsv($in, null, ',', '"', '');
        $col = array_flip($header);
        $q = static fn (string $v) => '"'.str_replace('"', '""', $v).'"';
        $buf = '';
        $n = 0;
        while (false !== ($r = fgetcsv($in, null, ',', '"', ''))) {
            if ([null] === $r) {
                continue;
            }
            $hash = password_hash($r[$col['password']], \PASSWORD_ARGON2ID, ['memory_cost' => 8, 'time_cost' => 1, 'threads' => 1]);
            $buf .= $r[$col['id']].','.$q($r[$col['email']]).','.$q($hash).','.$q($r[$col['handle']]).','.$q($r[$col['name']])."\n";
            if (++$n % 2000 === 0) {
                pg_put_line($db, $buf);
                $buf = '';
            }
        }
        if ('' !== $buf) {
            pg_put_line($db, $buf);
        }
        fclose($in);
        $this->endCopy($db);
        $this->exec($db, 'COMMIT');
    }

    private function endCopy(\PgSql\Connection $db): void
    {
        if (!pg_end_copy($db)) {
            throw new \RuntimeException(pg_last_error($db));
        }
    }

    /** Runs each job in a child process and fails if one of them fails. */
    private function parallel(array $jobs): void
    {
        $pids = [];
        foreach ($jobs as $job) {
            $pid = pcntl_fork();
            if (-1 === $pid) {
                throw new \RuntimeException('fork failed');
            }
            if (0 === $pid) {
                try {
                    $job();
                    $code = 0;
                } catch (\Throwable $e) {
                    fwrite(\STDERR, $e->getMessage()."\n");
                    $code = 1;
                }
                // Skip the parent's shutdown handlers and destructors.
                posix_kill(posix_getpid(), $code ? \SIGTERM : \SIGKILL);
            }
            $pids[] = $pid;
        }
        $failed = false;
        foreach ($pids as $pid) {
            pcntl_waitpid($pid, $status);
            $failed = $failed || !(pcntl_wifsignaled($status) && \SIGKILL === pcntl_wtermsig($status));
        }
        if ($failed) {
            throw new \RuntimeException('An import process failed.');
        }
    }
}
