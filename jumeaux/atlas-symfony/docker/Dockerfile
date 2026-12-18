FROM dunglas/frankenphp:php8.5-bookworm
RUN install-php-extensions pdo_pgsql
COPY docker/php.ini /usr/local/etc/php/conf.d/zz-atlas.ini
COPY docker/Caddyfile /etc/frankenphp/Caddyfile
COPY app /app
ENV APP_ENV=prod APP_DEBUG=0
RUN rm -rf /app/var && printf 'APP_SECRET=%s\n' "$(head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n')" > /app/.env.prod.local \
 && php -r 'require "/app/vendor/autoload.php"; (new Symfony\Component\Dotenv\Dotenv())->loadEnv("/app/.env"); $v=[]; foreach(["APP_ENV","APP_SECRET","DATABASE_URL"] as $k){$v[$k]=$_ENV[$k];} $v["APP_DEBUG"]="0"; file_put_contents("/app/.env.local.php","<?php return ".var_export($v,true).";\n");' \
 && php /app/bin/console cache:warmup --env=prod --no-debug && chmod -R a+rwX /app/var
