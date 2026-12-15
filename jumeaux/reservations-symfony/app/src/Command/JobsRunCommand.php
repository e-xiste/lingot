<?php

namespace App\Command;

use App\Clock;
use App\Jobs;
use Symfony\Component\Console\Attribute\AsCommand;
use Symfony\Component\Console\Attribute\Option;
use Symfony\Component\Console\Command\Command;
use Symfony\Component\Console\Output\OutputInterface;

#[AsCommand('app:jobs:run', 'Exécute la tâche planifiée (expiration, rappels)')]
final class JobsRunCommand
{
    public function __construct(private readonly Jobs $jobs, private readonly Clock $clock)
    {
    }

    public function __invoke(OutputInterface $out, #[Option('Ne rien faire si l\'horloge est fixée')] bool $auto = false): int
    {
        if ($auto && null !== $this->clock->fixed()) {
            return Command::SUCCESS;
        }
        $out->writeln(json_encode($this->jobs->run()));

        return Command::SUCCESS;
    }
}
