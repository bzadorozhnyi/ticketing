import type { Paginated } from "./pages.ts";
import { parseRecord, readNumber, readString, readStringOrNull } from "./parse.ts";

export type TicketEvent = {
  id: string;
  title: string;
  starts_at: string;
  sales_start_at: string;
  currency: string;
  venue: { id: string; name: string; city: string };
};

export type EventSummary = Pick<TicketEvent, "id" | "title" | "starts_at">;

export function parseEvent(value: unknown): TicketEvent {
  const event = parseRecord(value);
  const venue = parseRecord(event.venue);
  return {
    id: readString(event, "id"),
    title: readString(event, "title"),
    starts_at: readString(event, "starts_at"),
    sales_start_at: readString(event, "sales_start_at"),
    currency: readString(event, "currency"),
    venue: {
      id: readString(venue, "id"),
      name: readString(venue, "name"),
      city: readString(venue, "city"),
    },
  };
}

function parseEventArray(value: unknown): TicketEvent[] {
  if (!Array.isArray(value)) {
    throw new TypeError(`Expected an array, got "${typeof value}"`);
  }

  return value.map((item) => parseEvent(item));
}

export function parseEventPage(value: unknown): Paginated<TicketEvent> {
  const page = parseRecord(value);

  return {
    count: readNumber(page, "count"),
    next_page: readStringOrNull(page, "next_page"),
    previous_page: readStringOrNull(page, "previous_page"),
    results: parseEventArray(page["results"]),
  };
}
