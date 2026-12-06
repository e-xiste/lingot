<?php

namespace App\Command;

use App\Entity\User;
use Doctrine\DBAL\Connection;
use Symfony\Component\Console\Attribute\Argument;
use Symfony\Component\Console\Attribute\AsCommand;
use Symfony\Component\Console\Attribute\Option;
use Symfony\Component\Console\Command\Command;
use Symfony\Component\Console\Style\SymfonyStyle;
use Symfony\Component\PasswordHasher\Hasher\PasswordHasherFactoryInterface;

/**
 * Loads auth_user.csv (id,email,password in clear) into the users table.
 * Passwords are hashed with the application's hasher, in parallel worker processes;
 * clear passwords never reach the database.
 */
#[AsCommand(name: 'app:import-users', description: 'Import auth_user.csv, hashing the passwords')]
final class ImportUsersCommand
{
    public function __construct(
        private readonly Connection $db,
        private readonly PasswordHasherFactoryInterface $hashers,
    ) {
    }

    public function __invoke(
        SymfonyStyle $io,
        #[Argument(description: 'Path to auth_user.csv')] string $file,
        #[Option(description: 'Number of hashing processes')] int $workers = 8,
    ): int {
        $rows = $this->read($file);
        $hasher = $this->hashers->getPasswordHasher(User::class);
        $workers = max(1, min($workers, \count($rows)));
        $chunks = $rows ? array_chunk($rows, (int) ceil(\count($rows) / $workers)) : [];

        $tmp = [];
        $pids = [];
        foreach ($chunks as $i => $chunk) {
            $tmp[$i] = tempnam(sys_get_temp_dir(), 'users');
            $pid = \function_exists('pcntl_fork') ? pcntl_fork() : -1;
            if (0 === $pid) {
                $out = [];
                foreach ($chunk as [$id, $email, $password]) {
                    $out[] = [$id, $email, $hasher->hash($password)];
                }
                file_put_contents($tmp[$i], serialize($out));
                exit(0);
            }
            if ($pid > 0) {
                $pids[] = $pid;
                continue;
            }
            // No pcntl: hash in this process.
            file_put_contents($tmp[$i], serialize(array_map(static fn ($r) => [$r[0], $r[1], $hasher->hash($r[2])], $chunk)));
        }
        foreach ($pids as $pid) {
            pcntl_waitpid($pid, $status);
            if (0 !== pcntl_wexitstatus($status)) {
                $io->error('A hashing process failed.');

                return Command::FAILURE;
            }
        }

        $lines = [];
        foreach ($tmp as $path) {
            foreach (unserialize(file_get_contents($path)) as [$id, $email, $hash]) {
                $lines[] = $id."\t".self::copyEscape($email)."\t".$hash;
            }
            unlink($path);
        }
        $pdo = $this->db->getNativeConnection();
        $ok = !$lines || (method_exists($pdo, 'copyFromArray')
            ? $pdo->copyFromArray('users', $lines, "\t", '\\N', 'id,email,password')
            : $pdo->pgsqlCopyFromArray('users', $lines, "\t", '\\N', 'id,email,password'));
        if (!$ok) {
            $io->error('COPY users failed.');

            return Command::FAILURE;
        }
        $io->writeln(\sprintf('users: %d rows', \count($lines)));

        return Command::SUCCESS;
    }

    /**
     * @return list<array{0: int, 1: string, 2: string}>
     */
    private function read(string $file): array
    {
        $h = fopen($file, 'r');
        if (false === $h) {
            throw new \RuntimeException("Cannot read $file");
        }
        $header = fgetcsv($h, null, ',', '"', '');
        $header = array_map(static fn ($c) => trim(preg_replace('/^\xEF\xBB\xBF/', '', (string) $c)), $header ?: []);
        $col = array_flip($header);
        foreach (['id', 'email', 'password'] as $name) {
            if (!isset($col[$name])) {
                throw new \RuntimeException("Column $name missing in $file");
            }
        }
        $rows = [];
        while (false !== ($r = fgetcsv($h, null, ',', '"', ''))) {
            if ([null] === $r) {
                continue;
            }
            $rows[] = [(int) $r[$col['id']], trim($r[$col['email']]), $r[$col['password']]];
        }
        fclose($h);

        return $rows;
    }

    private static function copyEscape(string $v): string
    {
        return strtr($v, ['\\' => '\\\\', "\t" => '\\t', "\n" => '\\n', "\r" => '\\r']);
    }
}
