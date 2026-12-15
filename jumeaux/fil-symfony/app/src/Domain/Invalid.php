<?php

namespace App\Domain;

/** A refused input: 400 "invalid" in the API, a form-error on a page. */
final class Invalid extends \RuntimeException
{
}
