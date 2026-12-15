<?php

namespace App\MessageHandler;

use App\Message\WelcomeMail;
use Symfony\Component\DependencyInjection\Attribute\Autowire;
use Symfony\Component\Messenger\Attribute\AsMessageHandler;
use Symfony\Contracts\HttpClient\HttpClientInterface;

/** Spec 3.3: any status but 2xx, a refused connection or 5 s without answer is retried by Messenger. */
#[AsMessageHandler]
final class WelcomeMailHandler
{
    public function __construct(
        private readonly HttpClientInterface $http,
        #[Autowire('%env(MAIL_URL)%')] private readonly string $url,
        #[Autowire('%env(MAIL_KEY)%')] private readonly string $key,
    ) {
    }

    public function __invoke(WelcomeMail $mail): void
    {
        $response = $this->http->request('POST', $this->url, [
            'headers' => ['Authorization' => 'Bearer '.$this->key],
            'json' => ['to' => $mail->to, 'template' => 'welcome', 'handle' => $mail->handle],
            'timeout' => 5,
            'max_duration' => 5,
        ]);
        $status = $response->getStatusCode();
        if ($status < 200 || $status > 299) {
            throw new \RuntimeException('Mail service answered '.$status.'.');
        }
    }
}
