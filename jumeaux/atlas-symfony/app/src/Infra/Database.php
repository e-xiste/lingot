<?php

namespace App\Infra;

use Doctrine\DBAL\Connection;
use Doctrine\DBAL\DriverManager;
use Doctrine\DBAL\Tools\DsnParser;

final class Database
{
    public static function connect(string $url): Connection
    {
        $params = (new DsnParser(['pgsql' => 'pdo_pgsql']))->parse($url);
        // Paramètres envoyés par PQexecParams : requêtes paramétrées côté serveur, un seul aller-retour.
        $params['driverOptions'] = [\Pdo\Pgsql::ATTR_DISABLE_PREPARES => true];

        return DriverManager::getConnection($params);
    }
}
