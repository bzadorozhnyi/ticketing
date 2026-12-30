import uuid
from datetime import UTC, datetime, timedelta

import pytest
from fastapi import status


@pytest.mark.anyio
async def test_list_events_empty(async_client):
    response = await async_client.get("/api/v1/events")
    assert response.status_code == status.HTTP_200_OK
    assert response.json() == {
        "count": 0,
        "next_page": None,
        "previous_page": None,
        "results": [],
    }


@pytest.mark.anyio
async def test_list_events_ordered_by_starts_at(async_client, event_factory):
    now = datetime.now(UTC)
    later = await event_factory(starts_at=now + timedelta(days=10))
    sooner = await event_factory(starts_at=now + timedelta(days=5))

    response = await async_client.get("/api/v1/events")
    assert response.status_code == status.HTTP_200_OK
    ids = [item["id"] for item in response.json()["results"]]
    assert ids == [str(sooner.id), str(later.id)]


@pytest.mark.anyio
async def test_list_events_includes_venue(async_client, event_factory):
    event = await event_factory()

    response = await async_client.get("/api/v1/events")
    venue = response.json()["results"][0]["venue"]
    assert venue == {
        "id": str(event.venue.id),
        "name": event.venue.name,
        "city": event.venue.city,
    }


@pytest.mark.anyio
async def test_list_events_breaks_starts_at_ties_by_id(
    async_client, venue_factory, event_factory
):
    venue = await venue_factory()
    starts_at = datetime.now(UTC) + timedelta(days=7)
    ids = sorted(uuid.uuid7() for _ in range(4))
    for event_id in reversed(ids):
        await event_factory(id=event_id, venue=venue, starts_at=starts_at)

    seen = []
    for page in (1, 2):
        response = await async_client.get(
            "/api/v1/events", params={"page": page, "page_size": 2}
        )
        seen += [item["id"] for item in response.json()["results"]]

    assert seen == [str(event_id) for event_id in ids]


@pytest.mark.anyio
@pytest.mark.parametrize(
    "params",
    [{"page_size": 0}, {"page_size": 101}, {"page": 0}, {"page": 1_000_001}],
    ids=str,
)
async def test_list_events_rejects_invalid_pagination(async_client, params):
    response = await async_client.get("/api/v1/events", params=params)
    assert response.status_code == status.HTTP_422_UNPROCESSABLE_CONTENT


@pytest.mark.anyio
@pytest.mark.parametrize("events", [4, 5])
async def test_following_next_page_reads_every_event_once(
    async_client, event_factory, events
):
    created = {str((await event_factory()).id) for _ in range(events)}

    seen = []
    pages = 0
    url = "/api/v1/events?page_size=2"
    while url is not None:
        body = (await async_client.get(url)).json()
        assert body["count"] == events
        assert body["results"]
        seen += [item["id"] for item in body["results"]]
        pages += 1
        url = body["next_page"]

    assert len(seen) == events
    assert set(seen) == created
    assert pages == (events + 1) // 2


@pytest.mark.anyio
async def test_page_links_are_relative_and_keep_the_page_size(
    async_client, event_factory
):
    for _ in range(3):
        await event_factory()

    response = await async_client.get(
        "/api/v1/events", params={"page": 2, "page_size": 1}
    )

    assert response.json()["next_page"] == "/api/v1/events?page_size=1&page=3"
    assert response.json()["previous_page"] == "/api/v1/events?page_size=1&page=1"


@pytest.mark.anyio
async def test_a_page_past_the_end_is_empty(async_client, event_factory):
    await event_factory()

    response = await async_client.get("/api/v1/events", params={"page": 1_000_000})

    assert response.status_code == status.HTTP_200_OK
    assert response.json()["count"] == 1
    assert response.json()["next_page"] is None
    assert response.json()["results"] == []
