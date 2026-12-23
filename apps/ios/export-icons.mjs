// Run with Node after updating lucide-react. Xcode only needs the snapshot.
import { createRequire } from 'node:module';
import { readFileSync, writeFileSync } from 'node:fs';
const ui = createRequire(new URL('../../packages/ui/package.json', import.meta.url));
const icons = ui('lucide-react');
const { createElement } = ui('react');
const { renderToStaticMarkup } = ui('react-dom/server');
const names = 'Home Search Library Users Settings Music Music2 Heart Play Pause SkipBack SkipForward Shuffle Repeat Repeat1 ChevronDown ArrowLeft ListMusic MoreHorizontal Download CircleCheck Plus X Sparkles User Headphones Disc3 Radio ArrowDownToLine Flame Trophy Star Crown Award CalendarDays'.split(' ');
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
