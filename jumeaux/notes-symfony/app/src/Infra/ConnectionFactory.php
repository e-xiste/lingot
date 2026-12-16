<?php

namespace App\Infra;

use Doctrine\DBAL\Connection;
use Doctrine\DBAL\DriverManager;
use Doctrine\DBAL\Tools\DsnParser;

final class ConnectionFactory
{
    public static function create(string $url): Connection
    {
        $params = (new DsnParser(['postgres' => 'pdo_pgsql', 'postgresql' => 'pdo_pgsql', 'pgsql' => 'pdo_pgsql']))->parse($url);
        // One round trip per query: parameters are still sent apart from the SQL (PQexecParams).
        $params['driverOptions'] = [\Pdo\Pgsql::ATTR_DISABLE_PREPARES => true];

        return DriverManager::getConnection($params);
    }
}
