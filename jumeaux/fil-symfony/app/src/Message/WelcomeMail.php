<?php

namespace App\Message;

final class WelcomeMail
{
    public function __construct(public readonly string $to, public readonly string $handle)
    {
    }
}
