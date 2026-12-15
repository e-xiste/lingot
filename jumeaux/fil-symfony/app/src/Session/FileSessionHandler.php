<?php

namespace App\Session;

use Symfony\Component\DependencyInjection\Attribute\Autowire;
use Symfony\Component\HttpFoundation\Session\Storage\Handler\AbstractSessionHandler;

/**
 * File sessions without flock(): PHP's "files" handler locks the session for
 * the whole request, which serializes parallel requests of one user. A write
 * goes to a temporary file and is renamed, so a reader never sees half a file.
 * The directory is a Docker volume, emptied by "run.sh import".
 */
final class FileSessionHandler extends AbstractSessionHandler
{
    public function __construct(
        #[Autowire('%kernel.project_dir%/var/sessions')] private readonly string $dir,
        private readonly int $lifetime = 1209600,
    ) {
    }

    private function path(string $id): string
    {
        return $this->dir.'/sess_'.$id;
    }

    protected function doRead(#[\SensitiveParameter] string $sessionId): string
    {
        $file = $this->path($sessionId);
        $data = @file_get_contents($file);
        if (false === $data) {
            return '';
        }
        if (@filemtime($file) < time() - $this->lifetime) {
            @unlink($file);

            return '';
        }

        return $data;
    }

    protected function doWrite(#[\SensitiveParameter] string $sessionId, string $data): bool
    {
        if (!is_dir($this->dir)) {
            @mkdir($this->dir, 0700, true);
        }
        $tmp = $this->dir.'/.tmp_'.bin2hex(random_bytes(8));
        if (false === file_put_contents($tmp, $data)) {
            return false;
        }

        return rename($tmp, $this->path($sessionId));
    }

    protected function doDestroy(#[\SensitiveParameter] string $sessionId): bool
    {
        @unlink($this->path($sessionId));

        return true;
    }

    public function updateTimestamp(#[\SensitiveParameter] string $sessionId, string $data): bool
    {
        $file = $this->path($sessionId);
        // One touch per hour is enough to keep a 14-day session alive.
        if (@filemtime($file) < time() - 3600) {
            @touch($file);
        }

        return true;
    }

    public function close(): bool
    {
        return true;
    }

    public function gc(int $maxlifetime): int|false
    {
        $n = 0;
        foreach (glob($this->dir.'/sess_*') ?: [] as $file) {
            if (@filemtime($file) < time() - $this->lifetime && @unlink($file)) {
                ++$n;
            }
        }

        return $n;
    }
}
