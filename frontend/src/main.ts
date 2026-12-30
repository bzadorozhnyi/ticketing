import { groupBy } from "./group-by.ts";
import { orderMessage, toOrderState } from "./orders.ts";
import { formatPrice } from "./price.ts";
import { formatSeat } from "./seat-label.ts";
import { groupByRow, seatsInRow, sortSeats, type Seat } from "./seats.ts";
import { sectionPriceLabel, type Section } from "./sections.ts";

const seats: Seat[] = [
    { id: "c", row: 2, number: 10 },
    { id: "a", row: 1, number: 2 },
    { id: "b", row: 2, number: 9 },
];

const labels = sortSeats(seats).map((seat) => formatSeat(seat.row, seat.number));
console.log(labels);
console.log(seatsInRow(seats, 2).length);
console.log(formatPrice(150000, "UAH"));

console.log(groupByRow(seats))

const parterSection: Section = {
    id: "1",
    name: "Parter",
    seat_count: 10,
    price_minor: 90000
};
const balconySection: Section = {
    id: "2",
    name: "Balcony",
    seat_count: 20,
    price_minor: null
}
const standingSection: Section = {
    id: "3",
    name: "Standing",
    seat_count: 5,
    price_minor: 0
};
console.log(sectionPriceLabel(parterSection, "UAH"))
console.log(sectionPriceLabel(balconySection, "UAH"))
console.log(sectionPriceLabel(standingSection, "UAH"))

console.log(orderMessage(toOrderState("failed", "card_declined")))

console.log(groupBy(seats, (x: Seat) => x.number % 2))
