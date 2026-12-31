from django.urls import path, register_converter

from . import api, views


class Id:
    """Entier positif d'au plus 18 chiffres : tient dans un bigint."""

    regex = "[0-9]{1,18}"
    to_python = int
    to_url = str


register_converter(Id, "id")

urlpatterns = [
    path("", views.home),
    path("signup", views.signup),
    path("login", views.login),
    path("logout", views.logout),
    path("settings", views.settings),
    path("search", views.search),
    path("reminders", views.reminders),
    path("notebooks/<id:id>", views.notebook),
    path("notebooks/<id:id>/rename", views.notebook_rename),
    path("notebooks/<id:id>/delete", views.notebook_delete),
    path("notebooks/<id:id>/leave", views.leave),
    path("notebooks/<id:id>/members", views.members),
    path("notebooks/<id:id>/members/<id:user_id>/role", views.member_role),
    path("notebooks/<id:id>/members/<id:user_id>/remove", views.member_remove),
    path("notebooks/<id:id>/members/<id:user_id>/transfer", views.member_transfer),
    path("notes/<id:id>", views.note),
    path("notes/<id:id>/pin", views.note_pin),
    path("notes/<id:id>/unpin", views.note_unpin),
    path("notes/<id:id>/remind", views.note_remind),
    path("notes/<id:id>/keywords", views.note_keyword_add),
    path("notes/<id:id>/keywords/remove", views.note_keyword_remove),
    path("notes/<id:id>/delete", views.note_delete),
    path("notes/<id:id>/history", views.history),
    path("notes/<id:id>/versions/<id:number>", views.version),
    path("notes/<id:id>/versions/<id:number>/restore", views.version_restore),
    path("notes/<id:id>/attachments", views.attachment_add),
    path("notes/<id:id>/attachments/<id:attachment_id>", views.attachment),
    path("notes/<id:id>/attachments/<id:attachment_id>/remove", views.attachment_remove),
    path("api/me", api.endpoint(GET=api.me)),
    path("api/notebooks", api.endpoint(GET=api.notebook_list, POST=api.notebook_create)),
    path(
        "api/notebooks/<id:id>",
        api.endpoint(GET=api.notebook, PATCH=api.notebook_rename, DELETE=api.notebook_delete),
    ),
    path("api/notebooks/<id:id>/members", api.endpoint(GET=api.member_list, POST=api.member_invite)),
    path(
        "api/notebooks/<id:id>/members/<id:user_id>",
        api.endpoint(PATCH=api.member_change, DELETE=api.member_remove),
    ),
    path("api/notebooks/<id:id>/owner", api.endpoint(POST=api.notebook_owner)),
    path("api/notebooks/<id:id>/notes", api.endpoint(GET=api.note_list, POST=api.note_create)),
    path(
        "api/notes/<id:id>",
        api.endpoint(GET=api.note, PUT=api.note_edit, PATCH=api.note_label, DELETE=api.note_delete),
    ),
    path("api/notes/<id:id>/versions", api.endpoint(GET=api.version_list)),
    path("api/notes/<id:id>/versions/<id:number>/restore", api.endpoint(POST=api.version_restore)),
    path("api/search", api.endpoint(GET=api.search)),
    path("api/reminders", api.endpoint(GET=api.reminders)),
]

handler400 = "notes.views.bad_request"
handler404 = "notes.views.not_found"
handler500 = "notes.views.server_error"
