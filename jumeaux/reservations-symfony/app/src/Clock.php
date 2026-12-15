<?php

namespace App;

/** Horloge de l'application : réelle, ou fixée par un fichier partagé entre tous les processus. */
final class Clock
{
    public function __construct(private readonly string $clockFile)
    {
    }

    public function fixed(): ?int
    {
        $s = @file_get_contents($this->clockFile);

        return false === $s || '' === $s ? null : (int) $s;
    }

    public function now(): int
    {
        return $this->fixed() ?? time();
    }

    public function set(?int $t): void
    {
        if (null === $t) {
            @unlink($this->clockFile);

            return;
        }
        $tmp = $this->clockFile.'.'.bin2hex(random_bytes(6));
        file_put_contents($tmp, (string) $t);
        rename($tmp, $this->clockFile);
    }
}
