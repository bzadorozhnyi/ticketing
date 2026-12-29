from functools import lru_cache
from typing import Annotated

import jwt
from fastapi import Depends, Header
from loguru import logger

from core.exceptions import UnauthorizedException
from core.settings import settings

ALGORITHM = "EdDSA"
AUDIENCE = "ticketing-services"
# How far this service's clock may be from the gateway's.
LEEWAY_SECONDS = 5


class UserTokenVerifier:
    """Checks the token in which the gateway names the caller (ADR 0020). Several keys
    are accepted, so the gateway's key can be replaced while requests keep coming.
    """

    def __init__(self, *, public_keys: list[str]):
        if not public_keys:
            raise ValueError("AUTH__USER_TOKEN_PUBLIC_KEYS has no key")
        self.keys = [
            jwt.PyJWK({"kty": "OKP", "crv": "Ed25519", "x": key}) for key in public_keys
        ]

    def verify(self, token: str) -> str:
        """The user the token names, or jwt.InvalidTokenError."""
        for key in self.keys:
            try:
                claims = jwt.decode(
                    token,
                    key,
                    algorithms=[ALGORITHM],
                    audience=AUDIENCE,
                    leeway=LEEWAY_SECONDS,
                    options={"require": ["aud", "exp", "sub"]},
                )
            except jwt.InvalidSignatureError:
                continue
            if not claims["sub"]:
                raise jwt.InvalidTokenError("The token names no user")
            return claims["sub"]
        raise jwt.InvalidSignatureError("No key made this signature")


@lru_cache
def get_user_token_verifier() -> UserTokenVerifier:
    """Made at the start of the API (main.py), so a missing key stops the start and not
    every request. The saga and the relay share the settings and need no key."""
    return UserTokenVerifier(public_keys=settings.AUTH.USER_TOKEN_PUBLIC_KEYS)


async def get_user_id(
    verifier: Annotated[UserTokenVerifier, Depends(get_user_token_verifier)],
    x_user_token: Annotated[str | None, Header()] = None,
) -> str:
    """The caller, from the token the gateway signed."""
    if not x_user_token:
        raise UnauthorizedException("X-User-Token is missing")
    try:
        return verifier.verify(x_user_token)
    except jwt.InvalidTokenError as exc:
        logger.info("User token rejected: {}", exc)
        raise UnauthorizedException("Authentication required") from exc


UserIdDep = Annotated[str, Depends(get_user_id)]
