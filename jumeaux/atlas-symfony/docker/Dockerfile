FROM dunglas/frankenphp:php8.5-bookworm
RUN install-php-extensions pdo_pgsql apcu @composer
COPY docker/php.ini /usr/local/etc/php/conf.d/zz-atlas.ini
COPY docker/Caddyfile /etc/frankenphp/Caddyfile
COPY app /app
ENV APP_ENV=prod APP_DEBUG=0
COPY docker/dump-env.php /tmp/dump-env.php
RUN rm -rf /app/var && cd /app && composer dump-autoload --no-dev --classmap-authoritative --no-interaction --quiet && php /tmp/dump-env.php && php /app/bin/console cache:warmup --env=prod --no-debug && chmod -R a+rwX /app/var
