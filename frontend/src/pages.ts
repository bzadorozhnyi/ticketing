export type Paginated<T> = {
  count: number;
  next_page: string | null;
  previous_page: string | null;
  results: T[];
};
