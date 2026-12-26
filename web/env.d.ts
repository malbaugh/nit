declare module "*.svg" {
  /** The bundled file's URL. */
  const url: string;
  export default url;
}

/** The browser draws this page ahead of a click (`onceShown`, shared/lib/event.ts). Missing where it can't. */
interface Document {
  readonly prerendering?: boolean;
}
