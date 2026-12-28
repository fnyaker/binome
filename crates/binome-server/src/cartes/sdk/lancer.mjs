// Lance le back-end d'une carte : son code, puis ses appels, jusqu'à la fin.

import { _attendre, _signaler } from "./node_modules/binome/index.mjs";

const fatale = async (e) => {
  console.error(e);
  await _signaler(e);
  process.exit(1);
};
process.on("uncaughtException", fatale);
process.on("unhandledRejection", fatale);
try {
  await import("./principal.mjs");
  _attendre();
} catch (e) {
  await fatale(e);
}
