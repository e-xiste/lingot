FROM dunglas/frankenphp:php8.5-bookworm

RUN install-php-extensions pdo_pgsql pgsql apcu intl pcntl @composer

ENV APP_ENV=prod APP_DEBUG=0 COMPOSER_ALLOW_SUPERUSER=1
WORKDIR /app

COPY app/composer.json app/composer.lock app/symfony.lock ./
RUN composer install --no-dev --no-scripts --no-autoloader --prefer-dist --no-progress

COPY app/ ./
RUN rm -rf var && composer dump-autoload --no-dev --classmap-authoritative \
    && composer dump-env prod \
    && php bin/console cache:warmup \
    && mkdir -p var/sessions var/log

COPY docker/php.ini /usr/local/etc/php/conf.d/zz-fil.ini
COPY docker/Caddyfile /etc/frankenphp/Caddyfile
COPY docker/entrypoint.sh /usr/local/bin/fil-start
