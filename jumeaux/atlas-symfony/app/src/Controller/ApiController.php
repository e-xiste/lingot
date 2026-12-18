<?php

namespace App\Controller;

use App\Atlas\Atlas;
use App\Atlas\CityQuery;
use App\Infra\Text;
use Symfony\Component\HttpFoundation\JsonResponse;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\Routing\Attribute\Route;

final class ApiController
{
    private const JSON_FLAGS = JsonResponse::DEFAULT_ENCODING_OPTIONS | \JSON_UNESCAPED_UNICODE | \JSON_UNESCAPED_SLASHES;

    public function __construct(private readonly Atlas $atlas)
    {
    }

    private static function json(array $data, int $status = 200): JsonResponse
    {
        $r = new JsonResponse(null, $status);
        $r->setEncodingOptions(self::JSON_FLAGS);

        return $r->setData($data);
    }

    private static function invalid(): JsonResponse
    {
        return self::json(['error' => ['code' => 'invalid']], 400);
    }

    #[Route('/api/cities', methods: ['GET'])]
    public function cities(Request $request): JsonResponse
    {
        $cq = CityQuery::from($request->query->all(), $this->atlas->countries());
        if (null !== $cq->error) {
            return self::invalid();
        }
        $count = $this->atlas->count($cq);
        $offset = ($cq->page - 1) * $cq->size;
        $rows = $offset < $count ? $this->atlas->rows($cq, $offset, $cq->size) : [];

        return self::json(['count' => $count, 'page' => $cq->page, 'rows' => array_map(Atlas::json(...), $rows)]);
    }

    #[Route('/api/cities/suggest', methods: ['GET'])]
    public function suggest(Request $request): JsonResponse
    {
        $q = Text::clean($request->query->all()['q'] ?? null);
        if (null === $q || '' === $q || Text::len($q) > 50) {
            return self::invalid();
        }

        return self::json(['rows' => array_map(Atlas::json(...), $this->atlas->suggest($q))]);
    }

    #[Route('/api/countries/{code}', methods: ['GET'])]
    public function country(string $code): JsonResponse
    {
        $c = $this->atlas->country($code);
        if (null === $c) {
            return self::json(['error' => ['code' => 'not_found']], 404);
        }

        return self::json(['code' => $c['code'], 'name' => $c['name'], 'region' => $c['region'], 'population' => $c['population'], 'area' => $c['area'], 'city_count' => $c['city_count']]);
    }

    #[Route('/cities/export.{format}', requirements: ['format' => 'csv|json'], methods: ['GET'])]
    public function export(Request $request, string $format): Response
    {
        $cq = CityQuery::from($request->query->all(), $this->atlas->countries(), false);
        if (null !== $cq->error) {
            return self::invalid();
        }
        $rows = $this->atlas->rows($cq, 0, 10_000);
        if ('json' === $format) {
            $r = self::json(['rows' => array_map(Atlas::json(...), $rows)]);
        } else {
            $out = "id,name,country,population,lat,lon\n";
            foreach ($rows as $c) {
                $name = $c['name'];
                if (strpbrk($name, ",\"\r\n") !== false) {
                    $name = '"'.str_replace('"', '""', $name).'"';
                }
                $out .= $c['id'].','.$name.','.$c['country'].','.$c['population'].','.Text::raw($c['lat']).','.Text::raw($c['lon'])."\n";
            }
            $r = new Response($out, 200, ['Content-Type' => 'text/csv; charset=utf-8']);
        }
        $r->headers->set('Content-Disposition', 'attachment; filename="villes.'.$format.'"');

        return $r;
    }
}
