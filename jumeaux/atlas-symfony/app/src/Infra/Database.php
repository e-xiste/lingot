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
        // DBAL désactive par défaut les requêtes préparées côté serveur ; Atlas garde les siennes d'une requête HTTP à l'autre.
        $params['driverOptions'] = [\Pdo\Pgsql::ATTR_DISABLE_PREPARES => false];

        return DriverManager::getConnection($params);
    }
}
