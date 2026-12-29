// The moving background of the start-up screen: faceted rings of the icon's three colours leaving the centre.
// Plain WebGL, shared by the desktop window (splash.html) and the web page (frontend/index.html). Without WebGL the screen stays dark.
(() => {
  const canvas = document.getElementById('fx'), gl = canvas?.getContext('webgl');
  if (!gl) return;
  const program = gl.createProgram();
  for (const [type, source] of [[gl.VERTEX_SHADER, 'attribute vec2 p;void main(){gl_Position=vec4(p,0,1);}'], [gl.FRAGMENT_SHADER, `
    precision mediump float;
    uniform vec2 res; uniform float t;
    void main() {
      vec2 p = (gl_FragCoord.xy * 2. - res) / min(res.x, res.y);
      float d = length(p) - mod(p.x + p.y, .2) * .5;   // the diagonal step cuts the rings into facets
      vec3 glow = vec3(0.);
      for (int i = 0; i < 3; i++) {
        vec3 tint = i == 0 ? vec3(1., .54, .12) : i == 1 ? vec3(1., .18, .38) : vec3(1., .82, .25);
        float ring = abs(fract(d * 1.3 - t * .45 + float(i) * .06) - .5);
        glow += tint * .011 / (ring + .006);
      }
      glow *= mix(.15, 1., smoothstep(.35, 1.2, length(p)));   // quiet behind the logo
      gl_FragColor = vec4(vec3(.043, .059, .118) + glow * .8, 1.);
    }`]]) {
    const shader = gl.createShader(type);
    gl.shaderSource(shader, source); gl.compileShader(shader); gl.attachShader(program, shader);
  }
  gl.linkProgram(program); gl.useProgram(program);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW); // one triangle over the whole screen
  const at = gl.getAttribLocation(program, 'p');
  gl.enableVertexAttribArray(at); gl.vertexAttribPointer(at, 2, gl.FLOAT, false, 0, 0);
  const res = gl.getUniformLocation(program, 'res'), time = gl.getUniformLocation(program, 't');
  const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
  const draw = ms => {
    if (getComputedStyle(canvas).visibility === 'hidden') return; // the web page has faded the screen out: stop drawing
    const w = canvas.clientWidth, h = canvas.clientHeight;
    if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; gl.viewport(0, 0, w, h); }
    gl.uniform2f(res, w, h); gl.uniform1f(time, ms / 1000);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    if (!still) requestAnimationFrame(draw);
  };
  requestAnimationFrame(draw);
})();
