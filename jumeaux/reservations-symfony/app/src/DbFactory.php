<?php

namespace App;

use Doctrine\DBAL\Connection;
use Doctrine\DBAL\DriverManager;

final class DbFactory
{
    /** Connexion paresseuse, gardée ouverte par chaque worker, avec ses requêtes préparées. */
    public static function create(int $port, string $password): Connection
    {
        return DriverManager::getConnection([
            'driver' => 'pdo_pgsql',
            'host' => '127.0.0.1',
            'port' => $port,
            'dbname' => 'resa',
            'user' => 'resa',
            'password' => $password,
            'wrapperClass' => PreparedConnection::class,
            // DBAL désactive par défaut la préparation côté serveur de pdo_pgsql : on la rétablit.
            'driverOptions' => [\Pdo\Pgsql::ATTR_DISABLE_PREPARES => false],
        ]);
    }
}
