import { groupBy } from "./group-by.ts";

export type Seat = { id: string; row: number; number: number };

export function sortSeats(seats: Seat[]): Seat[] {
  return seats.toSorted((a, b) => a.row - b.row || a.number - b.number);
}

export function seatsInRow(seats: Seat[], row: number): Seat[] {
  return seats.filter((seat) => seat.row === row);
}

export function groupByRow(seats: Seat[]): Map<number, Seat[]> {
  return groupBy(seats, (x: Seat) => x.row);
}
