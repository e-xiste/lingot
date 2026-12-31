from django.urls import path, register_converter

from todo import api, views


class IdConverter:
    """Un identifiant bigint : au-delà de 18 chiffres, l'adresse n'existe pas."""

    regex = "[0-9]{1,18}"
    to_python = staticmethod(int)
    to_url = staticmethod(str)


register_converter(IdConverter, "id")

urlpatterns = [
    path("", views.dashboard),
    path("signup", views.signup),
    path("login", views.login),
    path("logout", views.logout),
    path("today", views.today),
    path("settings", views.settings),
    path("lists", views.list_create),
    path("lists/<id:list_id>", views.list_page),
    path("lists/<id:list_id>/rename", views.list_rename),
    path("lists/<id:list_id>/delete", views.list_delete),
    path("lists/<id:list_id>/tasks", views.task_create),
    path("lists/<id:list_id>/share", views.share),
    path("lists/<id:list_id>/share/revoke", views.share_revoke),
    path("tasks/<id:task_id>", views.task_page),
    path("tasks/<id:task_id>/toggle", views.task_toggle),
    path("tasks/<id:task_id>/delete", views.task_delete),
    path("tasks/<id:task_id>/tags", views.tag_add),
    path("tasks/<id:task_id>/tags/<id:tag_id>/remove", views.tag_remove),
    path("api/lists", api.lists),
    path("api/lists/<id:list_id>/tasks", api.tasks),
]

handler400 = "todo.errors.bad_request"
handler403 = "todo.errors.forbidden"
handler404 = "todo.errors.not_found"
handler500 = "todo.errors.server_error"
