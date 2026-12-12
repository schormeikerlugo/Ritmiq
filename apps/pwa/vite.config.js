import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import { VitePWA } from 'vite-plugin-pwa';
import { resolve } from 'node:path';
import { readFileSync } from 'node:fs';

const pkg = JSON.parse(readFileSync(resolve(process.cwd(), 'package.json'), 'utf8'));
// Sello de build: fecha legible para mostrar en "Acerca de" y confirmar
// que la PWA se actualizó. Se inyecta en tiempo de build.
const BUILD_DATE = new Date().toISOString().slice(0, 10);

export default defineConfig({
  envDir: resolve(process.cwd(), '../..'),
  define: {
    __APP_VERSION__: JSON.stringify(pkg.version),
    __BUILD_DATE__: JSON.stringify(BUILD_DATE),
  },
  plugins: [
    react(),
    VitePWA({
      // 'prompt': cuando hay una versión nueva, NO recargamos solos (eso
      // cortaría la reproducción). Avisamos con un toast "Actualizar" y el
      // usuario decide. Las descargas (IndexedDB) nunca se borran al
      // actualizar el SW; solo se reinician al desinstalar la PWA.
      registerType: 'prompt',
      includeAssets: [
        'favicon.ico', 'favicon.svg',
        'apple-touch-icon.png',
        'icon-192.png', 'icon-512.png', 'icon-512-maskable.png',
        'logotipo.png',
        // Apple touch startup images \u2014 splash screens iOS PWA.
        // Cada uno se aplica a un device concreto via media query en
        // index.html. Sin includirlos aqui, Vite no los copia a dist/.
        'splash/iphone-se.png',
        'splash/iphone-x.png',
        'splash/iphone-12.png',
        'splash/iphone-14pro.png',
        'splash/iphone-12promax.png',
        'splash/iphone-14promax.png',
        'splash/iphone-16pro.png',
        'splash/iphone-16promax.png',
        'splash/ipad-air.png',
        'splash/ipad-pro-12.png',
        // Screenshots para la ficha de instalación de la PWA.
        'screenshots/mobile-1.png',
        'screenshots/mobile-2.png',
      ],
      manifest: {
        // id explicito recomendado para PWAs publicadas — sin esto iOS y
        // Chrome pueden confundir instancias si start_url cambia. Es la
        // identidad estable de la app a nivel sistema operativo.
        id: '/',
        name: 'Ritmiq',
        short_name: 'Ritmiq',
        description: 'Reproductor de música personal',
        theme_color: '#0a0a0c',
        background_color: '#0a0a0c',
        display: 'standalone',
        // display_override: preferencia ordenada de modo de visualización.
        // Si el navegador soporta un modo más inmersivo cae al siguiente.
        display_override: ['standalone', 'minimal-ui'],
        orientation: 'portrait',
        // Categorías: mejoran la ficha en tiendas/instaladores de PWA.
        categories: ['music', 'entertainment'],
        lang: 'es',
        dir: 'ltr',
        // launch_handler: al reabrir la PWA, reusar la ventana/cliente ya
        // abierto en vez de crear uno nuevo (evita instancias duplicadas y
        // que se corte la reproducción).
        launch_handler: { client_mode: 'navigate-existing' },
        // start_url incluye source=pwa para que el server pueda distinguir
        // arranques desde el home screen vs visitas web normales (utiles
        // para analytics y para que la PWA marque "instalada" en su
        // localStorage al primer boot standalone).
        start_url: '/?source=pwa',
        scope: '/',
        icons: [
          { src: '/icon-192.png', sizes: '192x192', type: 'image/png', purpose: 'any' },
          { src: '/icon-512.png', sizes: '512x512', type: 'image/png', purpose: 'any' },
          { src: '/icon-512-maskable.png', sizes: '512x512', type: 'image/png', purpose: 'maskable' },
          { src: '/apple-touch-icon.png', sizes: '180x180', type: 'image/png' },
        ],
        // Accesos rápidos: al mantener pulsado el icono (iOS 26 / Android)
        // aparecen estas acciones. Cada url usa ?go=<vista> que App.jsx
        // interpreta al arrancar para navegar directo.
        shortcuts: [
          {
            name: 'Buscar música',
            short_name: 'Buscar',
            description: 'Busca y reproduce cualquier canción',
            url: '/?source=pwa&go=search',
            icons: [{ src: '/icon-192.png', sizes: '192x192', type: 'image/png' }],
          },
          {
            name: 'Favoritas',
            short_name: 'Favoritas',
            description: 'Tu playlist de favoritas',
            url: '/?source=pwa&go=favorites',
            icons: [{ src: '/icon-192.png', sizes: '192x192', type: 'image/png' }],
          },
          {
            name: 'Amigos',
            short_name: 'Amigos',
            description: 'Actividad y compartidos',
            url: '/?source=pwa&go=friends',
            icons: [{ src: '/icon-192.png', sizes: '192x192', type: 'image/png' }],
          },
          {
            name: 'Descargas',
            short_name: 'Descargas',
            description: 'Tu música offline',
            url: '/?source=pwa&go=downloads',
            icons: [{ src: '/icon-192.png', sizes: '192x192', type: 'image/png' }],
          },
        ],
        // Web Share Target: Ritmiq aparece en la hoja de "Compartir" de iOS/
        // Android. Al compartir un enlace (YouTube, Ritmiq) o texto hacia
        // Ritmiq, se abre con ?shared_url=… / ?shared_text=… y App.jsx lo
        // enruta a búsqueda/importación. method GET (sin archivos) es lo que
        // iOS soporta de forma fiable.
        share_target: {
          action: '/?source=share_target',
          method: 'GET',
          params: {
            title: 'shared_title',
            text: 'shared_text',
            url: 'shared_url',
          },
        },
        // Screenshots: enriquecen la ficha de instalación (form_factor
        // narrow = móvil). Se generan en public/screenshots/.
        screenshots: [
          {
            src: '/screenshots/mobile-1.png',
            sizes: '1080x1920',
            type: 'image/png',
            form_factor: 'narrow',
            label: 'Reproductor de Ritmiq',
          },
          {
            src: '/screenshots/mobile-2.png',
            sizes: '1080x1920',
            type: 'image/png',
            form_factor: 'narrow',
            label: 'Tu biblioteca y playlists',
          },
        ],
      },
      workbox: {
        globPatterns: ['**/*.{js,css,html,svg,png,ico,woff2}'],
        navigateFallback: '/index.html',
        // Purga las precaches de versiones anteriores al activarse el SW
        // nuevo, para que el almacenamiento de assets no crezca sin límite
        // entre actualizaciones. NO afecta a IndexedDB (descargas/offline).
        cleanupOutdatedCaches: true,
        // Inyecta handlers de Web Push y notification click en el SW
        // auto-generado por VitePWA. El archivo vive en public/ y se sirve
        // como /sw-push.js junto al sw.js de workbox.
        importScripts: ['/sw-push.js'],
        // El Service Worker NUNCA debe interceptar peticiones de audio:
        // los `<audio>` con Range requests rompen si el SW responde con
        // cuerpos completos, y en iOS eso suspende la reproducción en
        // background. Excluimos rutas /stream/, dominios de tunnel y blobs.
        navigateFallbackDenylist: [/\/stream\//, /\.trycloudflare\.com/, /\.cfargotunnel\.com/],
        runtimeCaching: [
          {
            urlPattern: /^https:\/\/[\w-]+\.supabase\.co\/storage\/v1\/object\/public\/avatars\//,
            handler: 'CacheFirst',
            options: {
              cacheName: 'ritmiq-avatars',
              expiration: { maxEntries: 300, maxAgeSeconds: 30 * 86400, purgeOnQuotaError: true },
              cacheableResponse: { statuses: [0, 200] },
            },
          },
          {
            urlPattern: /^https:\/\/(?:[\w-]+\.mzstatic\.com|[\w-]+\.dzcdn\.net|i\.scdn\.co|[\w-]+\.googleusercontent\.com|[\w-]+\.ggpht\.com)\//,
            handler: 'CacheFirst',
            options: {
              cacheName: 'ritmiq-official-covers',
              expiration: { maxEntries: 600, maxAgeSeconds: 14 * 86400, purgeOnQuotaError: true },
              cacheableResponse: { statuses: [0, 200] },
            },
          },
          {
            // Covers de Supabase Storage (cover_url personalizado del usuario,
            // playlists con cover propio, etc.).
            urlPattern: /^https:\/\/[\w-]+\.supabase\.co\/storage\/v1\/object\/public\//,
            handler: 'CacheFirst',
            options: {
              cacheName: 'ritmiq-covers',
              cacheableResponse: { statuses: [0, 200] },
              expiration: { maxEntries: 500, maxAgeSeconds: 60 * 60 * 24 * 30 },
            },
          },
          {
            // YouTube thumbnails (i.ytimg.com / i9.ytimg.com / i1.ytimg.com).
            // Es la fuente mas grande de covers en la app: cada track
            // recomendado, cada resultado de search, todo el historial.
            // CacheFirst con LRU 1000 entries / 30 dias \u2014 mas grande que
            // ritmiq-covers porque el catalogo YouTube es enorme y el user
            // vuelve a ver los mismos tracks frecuentemente. (Fase 7.3)
            urlPattern: /^https:\/\/i[0-9]*\.ytimg\.com\/.*/,
            handler: 'CacheFirst',
            options: {
              cacheName: 'ritmiq-yt-covers',
              expiration: { maxEntries: 1000, maxAgeSeconds: 60 * 60 * 24 * 30 },
              cacheableResponse: { statuses: [0, 200] },
            },
          },
          {
            // Imagenes de artistas de Last.fm (CDN Fastly). Vienen via
            // artist-detail edge function. Volumen menor que YouTube pero
            // mismo patron: misma URL re-visitada al volver al artista.
            urlPattern: /^https:\/\/lastfm\.freetls\.fastly\.net\/.*/,
            handler: 'CacheFirst',
            options: {
              cacheName: 'ritmiq-artist-covers',
              expiration: { maxEntries: 300, maxAgeSeconds: 60 * 60 * 24 * 30 },
              cacheableResponse: { statuses: [0, 200] },
            },
          },
          {
            // Streaming desde el LAN server / tunnel: bypass total para que
            // Range requests funcionen y el <audio> mantenga la sesión activa.
            urlPattern: /\/stream\//,
            handler: 'NetworkOnly',
          },
          {
            urlPattern: /^https:\/\/[a-z0-9-]+\.trycloudflare\.com\//,
            handler: 'NetworkOnly',
          },
          {
            urlPattern: /^https:\/\/[a-z0-9-]+\.cfargotunnel\.com\//,
            handler: 'NetworkOnly',
          },
          {
            // Edge Function resolve-stream: nunca cachear.
            urlPattern: /\/functions\/v1\/resolve-stream/,
            handler: 'NetworkOnly',
          },
          {
            // Carátulas de Supabase local (HTTP) — no cacheamos en SW para
            // evitar mezcla con HTTPS productivo. Solo bypass.
            urlPattern: /^http:\/\/127\.0\.0\.1:\d+\//,
            handler: 'NetworkOnly',
          },
        ],
      },
    }),
  ],
  server: {
    port: 5173,
    host: true,        // expone 0.0.0.0 para que el iPhone en LAN llegue
    strictPort: true,
  },
  build: {
    // Limite del warning ajustado a 950 KB tras Fase 7.
    //
    // Post-Fase 7 el bundle inicial es ~931 KB raw / ~287 KB gzip. 13
    // chunks lazy adicionales (Settings, Stats, Friends, Auth, etc.) que
    // se descargan on-demand y no cuentan para este warning.
    //
    // Si el inicial supera 950 KB, hay que evaluar mover algo mas a lazy
    // o investigar imports recien anadidos.
    chunkSizeWarningLimit: 950,
  },
});
