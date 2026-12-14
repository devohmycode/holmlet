import { createStore } from "../../lib/store";

export const barRequest = createStore<{ article: number | null }>({ article: null });
