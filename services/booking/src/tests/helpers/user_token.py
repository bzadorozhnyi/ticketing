"""Tokens as the gateway signs them, with the development key of docker-compose.yml."""

import base64
import json
import os
import time

import jwt
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.serialization import load_der_private_key

DEV_KEY = "MC4CAQAwBQYDK2VwBCIEIPX8wwReo1vKsgSCCqhptx/YJUbjF/kPyjQEh0ZeHvSe"
DEV_PUBLIC_KEY = "JnylMXfD2egY4SddfJVwwkkRdrf1s6rPU_UeBUbtEzc"


def accept_dev_key() -> None:
    """Must run before core.settings is imported."""
    os.environ["AUTH__USER_TOKEN_PUBLIC_KEYS"] = json.dumps([DEV_PUBLIC_KEY])


def user_token(user: str, *, key: str = DEV_KEY, **claims) -> str:
    private_key = load_der_private_key(base64.b64decode(key), password=None)
    assert isinstance(private_key, Ed25519PrivateKey)
    payload = {
        "sub": user,
        "aud": "ticketing-services",
        "exp": int(time.time()) + 60,
        **claims,
    }
    return jwt.encode(payload, private_key, algorithm="EdDSA")
