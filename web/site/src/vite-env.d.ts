/// <reference types="vite/client" />

interface ImportMetaEnv {
  readonly VITE_IOS_TESTFLIGHT_URL?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}

declare const __APP_VERSION__: string;
