<?php

namespace App;

/** Refus métier. Le code est celui de l'API (annexe B). */
final class DomainError extends \RuntimeException
{
    public const STATUS = [
        'invalid' => 400, 'invalid_code' => 400, 'unauthorized' => 401, 'forbidden' => 403, 'not_found' => 404,
        'slot_taken' => 409, 'invalid_state' => 409, 'too_late' => 409,
    ];
    public const TEXT = [
        'invalid' => 'Demande invalide.',
        'invalid_code' => 'Ce code de remise n\'est pas valable.',
        'slot_taken' => 'Ce créneau n\'est plus libre.',
        'invalid_state' => 'L\'état de la réservation ne permet pas cette action.',
        'too_late' => 'Il est trop tard pour annuler cette réservation.',
        'not_found' => 'Introuvable.',
        'forbidden' => 'Accès refusé.',
        'unauthorized' => 'Authentification requise.',
    ];

    public function __construct(public readonly string $errorCode)
    {
        parent::__construct($errorCode);
    }

    public function text(): string
    {
        return self::TEXT[$this->errorCode];
    }
}
