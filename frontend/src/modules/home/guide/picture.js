/* The file of a step's picture: the one of the chosen language (shots/<lang>/<name>.webp), else the Vietnamese one (shots/<name>.webp). */
export const pick = (files, name, lang) => name ? files[`./shots/${lang}/${name}.webp`] || files[`./shots/${name}.webp`] : undefined;
