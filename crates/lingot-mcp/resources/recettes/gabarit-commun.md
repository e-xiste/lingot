# Recette : ce que le gabarit commun affiche (utilisateur courant, menu)

Le gabarit `layout` sert toutes les pages. Ce qu'il lit se déclare une fois, pas dans chaque page :

```sql
view who() returns one as
  select p.name, p.role, p.role = 'admin' as admin
  from profiles p where p.user_id = session.user_id;
policy who: public;

layout "base.html" load me = who();

page "/" () load items = catalogue() render "home.html" layout "base.html";
page "/login" () render "login.html" layout "base.html";
```

```html
<nav>
  {{#if session.user_id}}
    <span>{{me.name}}</span>
    {{#if me.admin}}<a href="/admin">Administration</a>{{/if}}
    <form lingot-action="auth_logout" lingot-then="/"><button>Quitter</button></form>
  {{else}}
    <a href="/login">Connexion</a>
  {{/if}}
</nav>
{{> content}}
```

- La vue est `public`, sans `scan` (E0511). Filtre-la toi-même par `session.user_id` : rien ne t'y oblige, et une vue non filtrée montrerait ses lignes à tout visiteur.
- `returns one` sans ligne (anonyme, compte sans profil) : les champs valent `null`, la page n'est pas refusée. « Connecté ? » se teste par `session.user_id`. Dans un `load` de page, la même vue répondrait 404.
- Arguments : littéraux ou `session.user_id`, jamais un paramètre de page. Plusieurs `load` à la suite, une déclaration par gabarit.
- `<meta name="viewport">` : Lingot le pose dans `<head>` s'il manque.
- Le nom (`me`) est lu par le gabarit commun, la page et leurs inclusions ; une page ne déclare pas un `load` du même nom.
- Un rôle se teste par un drapeau projeté (`p.role = 'admin' as admin`) ; nombres et dates : `{{#if me.unread > 0}}`.
- Ce chargement ne protège rien : l'accès d'une page découle de ses propres `load`, ou de `authenticated`. Les pages d'erreur 4xx (page refusée, formulaire refusé, route inconnue : gabarit de `login_page`) s'y affichent avec ses seuls `load`, au statut inchangé ; un gabarit qui lit un `load` ou `params` de la page les laisse nues.
