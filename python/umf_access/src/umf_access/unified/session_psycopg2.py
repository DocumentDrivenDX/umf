# SPDX-License-Identifier: MIT OR Apache-2.0
from __future__ import annotations

from uuid import uuid4

from .session_policy import SessionError
from .session_sync import SyncSession


class _Savepoint:
    def __init__(self, connection):
        self.connection = connection
        self.name = "umf_" + uuid4().hex

    def __enter__(self):
        with self.connection.cursor() as cursor:
            cursor.execute('SAVEPOINT "' + self.name + '"')
        return self

    def __exit__(self, kind, *_):
        with self.connection.cursor() as cursor:
            if kind is not None:
                cursor.execute('ROLLBACK TO SAVEPOINT "' + self.name + '"')
            cursor.execute('RELEASE SAVEPOINT "' + self.name + '"')


class _Connection:
    def __init__(self, native):
        if native.async_:
            raise SessionError("Psycopg2 asynchronous connections are unsupported; use Psycopg3 AsyncSession")
        self.native = native

    @property
    def info(self):
        return self

    @property
    def transaction_status(self):
        return self.native.get_transaction_status()

    def transaction(self):
        return self.native if self.transaction_status == 0 else _Savepoint(self.native)

    def cursor(self):
        return self.native.cursor()

    def close(self):
        self.native.close()


class Psycopg2Session(SyncSession):
    def _prepare_connection(self, connection):
        return _Connection(connection)

    def _control_cursor(self, connection):
        from psycopg2.extensions import cursor
        return connection.native.cursor(cursor_factory=cursor)
