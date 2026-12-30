from fastapi import Request

from core.pagination import PageParamsDep
from events.endpoints.v1.routes.router import router
from events.endpoints.v1.schemas.response.event import EventOut, EventPageOut
from events.use_cases.list_events import ListEventsUseCaseDep


@router.get("", response_model=EventPageOut)
async def list_events(
    request: Request, use_case: ListEventsUseCaseDep, params: PageParamsDep
) -> EventPageOut:
    page = await use_case.execute(limit=params.page_size, offset=params.offset)
    return EventPageOut.build(
        results=[EventOut.from_dto(dto) for dto in page.events],
        count=page.count,
        params=params,
        request=request,
    )
