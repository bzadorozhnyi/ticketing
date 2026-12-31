import { expect, test } from "vitest";
import { sortSeats, type Seat } from "./seats.ts";

test("sorts seats by row", () => {
  const seat1 = { id: "1", row: 1, number: 1 };
  const seat2 = { id: "2", row: 2, number: 1 };
  const seat3 = { id: "3", row: 3, number: 1 };

  const seats: Seat[] = [seat2, seat3, seat1];

  const sortedSeats = sortSeats(seats);

  expect(sortedSeats).toEqual([seat1, seat2, seat3]);
});

test("sorts seats in one row by number", () => {
  const seat9 = { id: "a", row: 1, number: 9 };
  const seat10 = { id: "b", row: 1, number: 10 };

  const sortedSeats = sortSeats([seat10, seat9]);

  expect(sortedSeats).toEqual([seat9, seat10]);
});

test("does not change the given seats", () => {
  const seat1 = { id: "1", row: 1, number: 1 };
  const seat2 = { id: "2", row: 2, number: 1 };
  const seat3 = { id: "3", row: 3, number: 1 };

  const seats: Seat[] = [seat2, seat3, seat1];

  sortSeats(seats);

  expect(seats).toEqual([seat2, seat3, seat1]);
});
