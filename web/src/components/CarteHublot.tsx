// Le décodeur et la prise de main ne se chargent qu'avec le premier bureau.

import { type ComponentProps, Suspense, lazy } from "solid-js";

const HublotVue = lazy(() => import("./HublotVue"));

export default function CarteHublot(props: ComponentProps<typeof HublotVue>) {
  return (
    <Suspense>
      <HublotVue {...props} />
    </Suspense>
  );
}
