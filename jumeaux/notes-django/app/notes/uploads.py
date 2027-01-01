"""Garde le nom exact du fichier envoyé : Django le tronque à 255 caractères et décode ses entités."""

import re

from django.core.files.uploadhandler import MemoryFileUploadHandler
from django.core.handlers.wsgi import WSGIRequest
from django.http.multipartparser import MultiPartParser


class NamedMemoryHandler(MemoryFileUploadHandler):
    def new_file(self, field_name, file_name, *args, **kwargs):
        self.request.upload_name = file_name
        super().new_file(field_name, file_name, *args, **kwargs)


class Parser(MultiPartParser):
    def sanitize_file_name(self, file_name):
        return re.split(r"[/\\]", file_name)[-1]


class NotesRequest(WSGIRequest):
    multipart_parser_class = Parser
    upload_name = ""
    user = None
