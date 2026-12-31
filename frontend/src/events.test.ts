import { expect, test } from "vitest";
import { parseEventPage } from "./events.ts";

const event = {
  id: "1",
  title: "Rock Night",
  starts_at: "2027-03-01T19:00:00Z",
  sales_start_at: "2027-01-15T09:00:00Z",
  currency: "UAH",
  venue: { id: "10", name: "Opera", city: "Lviv" },
};
const page = { count: 1, next_page: null, previous_page: null, results: [event] };

test("returns a valid page unchanged", () => {
  expect(parseEventPage(page)).toEqual(page);
});

test("accepts a page without events", () => {
  expect(parseEventPage({ ...page, count: 0, results: [] }).results).toEqual([]);
});

test.each([
  { name: "count is a string", body: { ...page, count: "1" } },
  { name: "next_page is a number", body: { ...page, next_page: 2 } },
  { name: "results is null", body: { ...page, results: null } },
  { name: "an event has no venue", body: { ...page, results: [{ ...event, venue: undefined }] } },
  { name: "the body is not an object", body: "Bad gateway" },
])("rejects a page when $name", ({ body }) => {
  expect(() => parseEventPage(body)).toThrow(TypeError);
});
