<?php

namespace App;

use Doctrine\DBAL\Cache\QueryCacheProfile;
use Doctrine\DBAL\Connection;
use Doctrine\DBAL\ParameterType;
use Doctrine\DBAL\Result;
use Doctrine\DBAL\Statement;

/**
 * Connexion DBAL qui garde ses requêtes préparées côté serveur, d'une requête HTTP à l'autre.
 *
 * En mode worker la connexion vit aussi longtemps que le processus : préparer une fois chaque texte SQL
 * épargne à PostgreSQL l'analyse et, après quelques exécutions, la planification (de loin le premier coût
 * des listes à cinq jointures). Les paramètres restent liés, jamais interpolés.
 */
final class PreparedConnection extends Connection
{
    /** @var array<string, Statement> */
    private array $statements = [];

    public function executeQuery(string $sql, array $params = [], array $types = [], ?QueryCacheProfile $qcp = null): Result
    {
        return $this->bound($sql, $params, $types)->executeQuery();
    }

    public function executeStatement(string $sql, array $params = [], array $types = []): int|string
    {
        return $this->bound($sql, $params, $types)->executeStatement();
    }

    public function close(): void
    {
        $this->statements = [];
        parent::close();
    }

    private function bound(string $sql, array $params, array $types): Statement
    {
        if (!isset($this->statements[$sql]) && \count($this->statements) >= 300) {
            $this->statements = []; // garde-fou : les textes distincts sont en nombre borné, on repart de zéro au-delà
        }
        $st = $this->statements[$sql] ??= $this->prepare($sql);
        foreach ($params as $i => $v) {
            $st->bindValue($i + 1, $v, $types[$i] ?? (\is_int($v) ? ParameterType::INTEGER : (null === $v ? ParameterType::NULL : ParameterType::STRING)));
        }

        return $st;
    }
}
