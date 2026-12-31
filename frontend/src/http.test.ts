import { afterEach, expect, test, vi } from "vitest";
import { fetchJson, HttpError } from "./http.ts";

afterEach(() => {
  vi.unstubAllGlobals();
});

function serverAnswers(status: number, body: unknown) {
  const fakeFetch = vi.fn<typeof fetch>(async () => Response.json(body, { status }));
  vi.stubGlobal("fetch", fakeFetch);
  return fakeFetch;
}

test("returns the body and sends the token", async () => {
  const fakeFetch = serverAnswers(200, { count: 1 });

  await expect(fetchJson("http://api/events", "secret")).resolves.toEqual({ count: 1 });

  const options = fakeFetch.mock.calls[0]?.[1];
  expect(options?.headers).toEqual({ Authorization: "Bearer secret" });
});

test("throws an HttpError with the status when the server refuses", async () => {
  serverAnswers(401, { code: "unauthorized" });

  await expect(fetchJson("http://api/events", "old")).rejects.toEqual(new HttpError(401));
});
