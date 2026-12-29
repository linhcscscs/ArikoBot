// Mirror the built UI into the ASP.NET app so both servers serve the same files.
import { cpSync, rmSync } from 'node:fs';
const to = new URL('../ArikoBot.Web/wwwroot', import.meta.url);
rmSync(to, { recursive: true, force: true });
cpSync(new URL('../arikobot/web', import.meta.url), to, { recursive: true });
