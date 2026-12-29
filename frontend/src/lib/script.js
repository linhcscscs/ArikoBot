/* How the script tab reads roles: the same rule as the pipeline (videotranslator/script.py ROLE), so the voice table
   lists the roles that will really be read. No UI, so node can test it. */
const ROLE = /^\s*(?:\[([^\]\n]{1,30})\]|([^\s:：\[(][^:：\n(]{0,29}?)\s*(?:\(([^)\n]{1,20})\))?\s*[:：](?!\/\/)(?<!\d[:：](?=\d)))\s*(.*)$/;
const NAME = /^[\p{L}\p{N} _.\-]{1,30}$/u; // what the server takes in "roles"; any other name is read with the default voice

/* role names in order of first appearance; the pipeline does not tell "An" from "an" */
export const roleNames = text => {
  const names = [];
  for (const raw of text.split('\n')) {
    const line = raw.trim();
    const m = line && !line.startsWith('#') && ROLE.exec(line);
    if (!m || !m[4].trim()) continue;
    const n = (m[1] || m[2]).trim();
    if (NAME.test(n) && !names.some(x => x.toLowerCase() === n.toLowerCase())) names.push(n);
  }
  return names;
};

/* the emotion words the chips insert: script.py (EMO) knows English and Vietnamese ones only */
export const EMOTIONS = ['happy', 'sad', 'angry', 'whisper', 'fear', 'surprise', 'calm', 'shout', 'tired', 'serious'];
