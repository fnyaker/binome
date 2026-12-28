// Le terminal pèse lourd : son code ne se charge qu'avec la première carte.

import { type ComponentProps, Suspense, lazy } from "solid-js";

const TerminalVue = lazy(() => import("./TerminalVue"));

export default function CarteTerminal(props: ComponentProps<typeof TerminalVue>) {
  return (
    <Suspense>
      <TerminalVue {...props} />
    </Suspense>
  );
}
