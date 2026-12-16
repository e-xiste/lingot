FROM dunglas/frankenphp:php8.5-bookworm

RUN install-php-extensions pdo_pgsql apcu @composer \
    && cp "$PHP_INI_DIR/php.ini-production" "$PHP_INI_DIR/php.ini"

COPY docker/Caddyfile /etc/frankenphp/Caddyfile

WORKDIR /app
ENV APP_ENV=prod APP_DEBUG=0

COPY app/composer.json app/composer.lock app/symfony.lock ./
RUN composer install --no-dev --no-scripts --no-autoloader --no-interaction --prefer-dist

COPY app/ ./
COPY sql/ /sql/
RUN composer dump-autoload --no-dev --classmap-authoritative \
    && composer dump-env prod \
    && php bin/console cache:warmup \
    && mkdir -p /data/files && chown -R www-data:www-data var /data

COPY docker/php.ini $PHP_INI_DIR/conf.d/zz-app.ini
