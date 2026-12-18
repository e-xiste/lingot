<?php
// Compile .env en .env.local.php pour la production, avec un APP_SECRET propre à l'image.
require '/app/vendor/autoload.php';
$v = (new Symfony\Component\Dotenv\Dotenv())->parse(file_get_contents('/app/.env'));
$v['APP_ENV'] = 'prod';
$v['APP_DEBUG'] = '0';
$v['APP_SECRET'] = bin2hex(random_bytes(32));
file_put_contents('/app/.env.local.php', '<?php return '.var_export($v, true).";\n");
