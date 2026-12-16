<?php

namespace App\Command;

use App\Domain\Text;
use Symfony\Component\Console\Attribute\Argument;
use Symfony\Component\Console\Attribute\AsCommand;
use Symfony\Component\Console\Attribute\Option;
use Symfony\Component\Console\Style\SymfonyStyle;
use Symfony\Component\PasswordHasher\Hasher\NativePasswordHasher;

/**
 * Import step: reads users.csv (clear passwords) and writes id,email,password_hash,name for COPY.
 * Imported passwords are hashed with bcrypt at a low cost, in parallel; Accounts::login() rehashes
 * them at the production cost on the first login (see LIVRAISON.md).
 */
#[AsCommand('app:hash-users', 'Hash the passwords of users.csv for the bulk import')]
final class HashUsersCommand
{
    public function __invoke(
        SymfonyStyle $io,
        #[Argument('users.csv to read')] string $in,
        #[Argument('CSV file to write')] string $out,
        #[Option('bcrypt cost of imported passwords')] int $cost = 4,
        #[Option('number of processes')] int $jobs = 4,
        #[Option('internal: shard to hash in this process')] int $shard = -1,
    ): int {
        if ($shard >= 0) {
            $this->hashShard($in, "$out.$shard", $cost, $jobs, $shard);

            return 0;
        }
        $children = [];
        for ($i = 0; $i < $jobs; ++$i) {
            $children[] = proc_open([\PHP_BINARY, $_SERVER['argv'][0], 'app:hash-users', $in, $out, "--cost=$cost", "--jobs=$jobs", "--shard=$i"], [], $pipes);
        }
        foreach ($children as $i => $child) {
            if (0 !== proc_close($child)) {
                $io->error("Shard $i failed.");

                return 1;
            }
        }
        $fh = fopen($out, 'w');
        fwrite($fh, "id,email,password_hash,name\n");
        for ($i = 0; $i < $jobs; ++$i) {
            $part = fopen("$out.$i", 'r');
            stream_copy_to_stream($part, $fh);
            fclose($part);
            unlink("$out.$i");
        }
        fclose($fh);

        return 0;
    }

    private function hashShard(string $in, string $out, int $cost, int $jobs, int $shard): void
    {
        $hasher = new NativePasswordHasher(null, null, $cost);
        $src = fopen($in, 'r');
        $dst = fopen($out, 'w');
        $header = fgetcsv($src, null, ',', '"', '');
        $col = array_flip($header);
        for ($n = 0; false !== ($row = fgetcsv($src, null, ',', '"', '')); ++$n) {
            if ($n % $jobs !== $shard || [null] === $row) {
                continue;
            }
            fputcsv($dst, [
                $row[$col['id']],
                Text::lower(trim($row[$col['email']])),
                $hasher->hash($row[$col['password']]),
                $row[$col['name']],
            ], ',', '"', '', "\n");
        }
        fclose($dst);
    }
}
