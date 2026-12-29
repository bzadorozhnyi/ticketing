import time

import jwt
import pytest
from fastapi import status

from core.settings import settings
from core.user import UserTokenVerifier, get_user_token_verifier
from main import app, lifespan
from tests.helpers.user_token import DEV_PUBLIC_KEY, user_token

OTHER_KEY = "MC4CAQAwBQYDK2VwBCIEIIuIHoJHBuvntG8Y1sEONtCZDmXzBHw2erC2yfhplIu1"
OTHER_PUBLIC_KEY = "maPSEQDCGiFzvCOBjJlAF0PDTz15AFJWZOwqAFMQ4TQ"
USER = "user-1"


@pytest.fixture
def verifier() -> UserTokenVerifier:
    return UserTokenVerifier(public_keys=[DEV_PUBLIC_KEY])


@pytest.mark.anyio
@pytest.mark.parametrize(
    "headers",
    [
        {"X-User-Id": USER},
        {"X-User-Token": user_token(USER, key=OTHER_KEY)},
        {"X-User-Token": "not a token"},
    ],
    ids=["a name", "another key's signature", "no token at all"],
)
async def test_only_the_gateway_s_signature_opens_an_order(
    async_client, order_factory, headers
):
    order = await order_factory(user_id=USER)
    url = f"/api/v1/orders/{order.id}"

    refused = await async_client.get(url, headers=headers)
    allowed = await async_client.get(url, headers={"X-User-Token": user_token(USER)})

    assert refused.status_code == status.HTTP_401_UNAUTHORIZED
    assert allowed.status_code == status.HTTP_200_OK


@pytest.mark.parametrize(
    "token",
    [
        user_token(USER, exp=int(time.time()) - 10),
        user_token(USER, aud="another-system"),
        user_token(""),
        # The classic attack on a public key: use it, as it is known, as a secret.
        jwt.encode(
            {"sub": USER, "aud": "ticketing-services", "exp": int(time.time()) + 60},
            DEV_PUBLIC_KEY,
            algorithm="HS256",
        ),
    ],
    ids=["expired", "for another system", "no user", "signed with the public key"],
)
def test_a_token_that_is_not_right_is_refused(verifier, token):
    with pytest.raises(jwt.InvalidTokenError):
        verifier.verify(token)


def test_two_keys_are_accepted_while_the_gateway_s_key_is_replaced():
    old, new = user_token(USER), user_token(USER, key=OTHER_KEY)

    both = UserTokenVerifier(public_keys=[DEV_PUBLIC_KEY, OTHER_PUBLIC_KEY])
    assert (both.verify(old), both.verify(new)) == (USER, USER)

    after = UserTokenVerifier(public_keys=[OTHER_PUBLIC_KEY])
    assert after.verify(new) == USER
    with pytest.raises(jwt.InvalidSignatureError):
        after.verify(old)


@pytest.mark.anyio
@pytest.mark.parametrize("keys", [[], ["not a key"]])
async def test_the_api_does_not_start_without_a_usable_key(monkeypatch, keys):
    monkeypatch.setattr(settings.AUTH, "USER_TOKEN_PUBLIC_KEYS", keys)
    get_user_token_verifier.cache_clear()

    with pytest.raises((ValueError, jwt.PyJWKError, jwt.InvalidKeyError)):
        async with lifespan(app):
            pass
