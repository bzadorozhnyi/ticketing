from typing import Annotated, Self

from fastapi import Query, Request
from pydantic import BaseModel, Field

MAX_PAGE = 1_000_000
MAX_PAGE_SIZE = 100


class PageParams(BaseModel):
    page: int = Field(default=1, ge=1, le=MAX_PAGE)
    page_size: int = Field(default=50, ge=1, le=MAX_PAGE_SIZE)

    @property
    def offset(self) -> int:
        return (self.page - 1) * self.page_size


PageParamsDep = Annotated[PageParams, Query()]


class Paginated[T](BaseModel):
    count: int
    next_page: str | None
    previous_page: str | None
    results: list[T]

    @classmethod
    def build(
        cls, *, results: list[T], count: int, params: PageParams, request: Request
    ) -> Self:
        has_next = params.page * params.page_size < count
        return cls(
            count=count,
            next_page=page_url(request, page=params.page + 1) if has_next else None,
            previous_page=(
                page_url(request, page=params.page - 1) if params.page > 1 else None
            ),
            results=results,
        )


def page_url(request: Request, *, page: int) -> str:
    """Relative: behind the gateway the service does not know its public address."""
    url = request.url.include_query_params(page=page)
    return f"{url.path}?{url.query}"
