// Run with Node after updating lucide-react. Xcode only needs the snapshot.
import { createRequire } from 'node:module';
import { readFileSync, writeFileSync } from 'node:fs';
const ui = createRequire(new URL('../../packages/ui/package.json', import.meta.url));
const icons = ui('lucide-react');
const { createElement } = ui('react');
const { renderToStaticMarkup } = ui('react-dom/server');
const names = 'Home Search Library Users Settings Music Music2 Heart Play Pause SkipBack SkipForward Shuffle Repeat Repeat1 ChevronDown ChevronRight ArrowLeft ListMusic MoreHorizontal Download CircleCheck Plus X Sparkles User Headphones Disc3 Radio ArrowDownToLine Flame Trophy Star Crown Award CalendarDays ListChecks ListPlus'.split(' ');
const svg = {};
for (const name of names) {
  for (const filled of [false, true]) {
    if (filled && !'Home Search Library Users Settings Heart Play Pause SkipBack SkipForward Flame Trophy Star Crown Sparkles'.split(' ').includes(name)) continue;
    svg[name + (filled ? 'Fill' : '')] = renderToStaticMarkup(createElement(icons[name], {
      color: '#000000', fill: filled ? '#000000' : 'none'
    })).replace(/ (class|aria-hidden)="[^"]*"/g, '');
  }
}
const license = readFileSync(ui.resolve('lucide-react/LICENSE'), 'utf8');
writeFileSync(new URL('lucide.json', import.meta.url), JSON.stringify({ license, svg }, null, 2) + '\n');

// Keep the full-color brand asset separate from the monochrome Lucide set.
const spotify = readFileSync(new URL('../../packages/ui/src/components/Icon/SpotifyIcon.jsx', import.meta.url), 'utf8');
const green = spotify.match(/const SPOTIFY_GREEN = '(#[0-9a-f]{6})'/i)?.[1];
const shapes = spotify.match(/<circle[\s\S]+?\/>\s*<path[\s\S]+?\/>/)?.[0];
if (!green || !shapes) throw new Error('Review the SpotifyIcon SVG before exporting');
const paths = shapes.replace('fill={fill}', `fill="${green}"`).replace('fill={ink}', 'fill="#000"').replace(/\s+/g, ' ');
writeFileSync(new URL('Spotify.svg', import.meta.url),
  `<svg xmlns="http://www.w3.org/2000/svg" width="168" height="168" viewBox="0 0 168 168">${paths}</svg>\n`);
