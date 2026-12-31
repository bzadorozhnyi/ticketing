import { expect, test } from "vitest";
import { formatPrice } from "./price.ts";

const NBSP = "\u00a0";

test("formats minor units as a price", () => {
  expect(formatPrice(150000, "UAH")).toBe(`UAH${NBSP}1,500.00`);
});

test("keeps the kopecks", () => {
  expect(formatPrice(15000050, "UAH")).toBe(`UAH${NBSP}150,000.50`);
});
