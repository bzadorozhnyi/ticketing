from pydantic import BaseModel


class User(BaseModel):
    """The user the gateway authenticated, as this server passes them on."""

    id: str
    # Signed by the gateway; this server has no key to make one for another user.
    token: str | None = None

    @property
    def headers(self) -> dict[str, str]:
        headers = {"X-User-Id": self.id}
        if self.token:
            headers["X-User-Token"] = self.token
        return headers
