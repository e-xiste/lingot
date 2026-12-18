FROM dunglas/frankenphp:php8.5-bookworm
HEALTHCHECK NONE
RUN install-php-extensions pdo_pgsql apcu @composer
COPY docker/php.ini /usr/local/etc/php/conf.d/zz-atlas.ini
COPY docker/Caddyfile /etc/frankenphp/Caddyfile
ENV APP_ENV=prod APP_DEBUG=0 COMPOSER_ALLOW_SUPERUSER=1
WORKDIR /app
COPY app/composer.json app/composer.lock app/symfony.lock /app/
RUN composer install --no-dev --no-scripts --no-autoloader --no-interaction --quiet
COPY app /app
COPY docker/dump-env.php /tmp/dump-env.php
RUN rm -rf /app/var && composer dump-autoload --no-dev --classmap-authoritative --no-interaction --quiet \
 && php /tmp/dump-env.php && php bin/console cache:warmup --env=prod --no-debug && chmod -R a+rwX /app/var
