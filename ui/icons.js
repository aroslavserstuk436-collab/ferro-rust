'use strict';
const shapes={
convert:'M3 8h17l-4-4m5 12H4l4 4',
history:'M3 11a9 9 0 1 1 2 7M3 4v7h6m3-4v5l3 2',
grid:'M4 3h5q1 0 1 1v5q0 1-1 1H4q-1 0-1-1V4q0-1 1-1M15 3h5q1 0 1 1v5q0 1-1 1h-5q-1 0-1-1V4q0-1 1-1M4 14h5q1 0 1 1v5q0 1-1 1H4q-1 0-1-1v-5q0-1 1-1M15 14h5q1 0 1 1v5q0 1-1 1h-5q-1 0-1-1v-5q0-1 1-1',
shield:'M12 2q5 3 8 3v6q0 7-8 11-8-4-8-11V5q4-.5 8-3M8.5 11.5l2.5 2.5 5-5',
settings:'M9.5 4L10 2h4l.5 2 2 1 2.2-.5 2 3.5-1.5 1.8.3 2.2 1.8 1.5-1.2 4-2.6.1-1.7 1.6L15 22H9l-.8-2.8-1.7-1.6-2.6-.1-1.2-4L4.5 12l.3-2.2L3.3 8l2-3.5L7.5 5ZM15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 1 1 7 0',
add:'M12 4v16M4 12h16',right:'M9 6l6 6-6 6',down:'M6 9l6 6 6-6',arrow:'M4 12h16m-6-6 6 6-6 6',
image:'M6 3h12q3 0 3 3v12q0 3-3 3H6q-3 0-3-3V6q0-3 3-3M10 8.5a1.5 1.5 0 1 1-3 0 1.5 1.5 0 1 1 3 0M4 19l5-5 3 3 5-6 4 4',
video:'M5 5h10q2 0 2 2v10q0 2-2 2H5q-2 0-2-2V7q0-2 2-2M17 10l5-3v10l-5-3',
audio:'M9 17.5V6l11-3v12M9 17.5a3.5 3 0 1 1-7 0 3.5 3 0 1 1 7 0M20 15a3.5 3 0 1 1-7 0 3.5 3 0 1 1 7 0',
doc:'M14 2H6q-2 0-2 2v16q0 2 2 2h12q2 0 2-2V8ZM14 2v6h6M8 12h8M8 16h6',
table:'M5 3h14q2 0 2 2v14q0 2-2 2H5q-2 0-2-2V5q0-2 2-2M3 9h18M3 15h18M10 9v12',
archive:'M3 3h18v5H3zM5 8v12h14V8M10 12h4',
model:'M12 2l9 5v10l-9 5-9-5V7ZM3 7l9 5 9-5m-9 5v10',
data:'M7 7l-5 5 5 5m10-10 5 5-5 5m-3-14-4 18',
sub:'M5 4h14q3 0 3 3v10q0 3-3 3H5q-3 0-3-3V7q0-3 3-3M6 12h3m4 0h5M6 16h7m4 0h1',
mail:'M4 5h16q2 0 2 2v10q0 2-2 2H4q-2 0-2-2V7q0-2 2-2M2 7l10 7L22 7',
font:'M3 8V4h18v4M12 4v16m-4 0h8',book:'M12 6q-4-3-10-2v15q6-1 10 2 4-3 10-2V4q-6-1-10 2v15',
check:'M4 12l5 5L20 6',close:'M6 6l12 12M6 18 18 6',search:'M18 10.5a7.5 7.5 0 1 1-15 0 7.5 7.5 0 1 1 15 0M16 16l5 5',
trash:'M3 6h18m-12 0V3h6v3m4 0-1 15H6L5 6m5 4v7m4-7v7',
folder:'M2 7q0-2 2-2h5l2 3h9q2 0 2 2v8q0 2-2 2H4q-2 0-2-2Z',
sliders:'M4 7h8m4 0h4m-8 0a2 2 0 1 0 4 0 2 2 0 1 0-4 0M4 17h4m4 0h8m-12 0a2 2 0 1 0 4 0 2 2 0 1 0-4 0',
stop:'M5 5h14v14H5Z',info:'M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M12 11v5M12 7v.2'
};
Object.assign(shapes,{
min:'M5 12H19',max:'M5 5H19V19H5Z',restore:'M9 5H19V15M5 9H15V19H5Z',
video:'M3.5 3.5h17Q22 3.5 22 5v14q0 1.5-1.5 1.5h-17Q2 20.5 2 19V5q0-1.5 1.5-1.5M6 4v16M18 4v16M3 8h3m-3 4h3m-3 4h3M18 8h3m-3 4h3m-3 4h3',
audio:'M5 2.5h14q2 0 2 2v15q0 2-2 2H5q-2 0-2-2v-15q0-2 2-2M11 15V9l6-2v6m-6 2a1.8 1.6 0 1 1-3.6 0 1.8 1.6 0 1 1 3.6 0M17 13a1.8 1.6 0 1 1-3.6 0 1.8 1.6 0 1 1 3.6 0',
folder:'M3 19 1.5 6q-.2-2 1.5-2h6l2.5 3h8q1.5 0 1.5 1.6V10M3 19l2-9h18l-2 9Z',
sliders:'M2 5h9m5 0h6M11 5a2.5 2.5 0 1 0 5 0 2.5 2.5 0 1 0-5 0M2 12h3m5 0h12M5 12a2.5 2.5 0 1 0 5 0 2.5 2.5 0 1 0-5 0M2 19h10m5 0h5M12 19a2.5 2.5 0 1 0 5 0 2.5 2.5 0 1 0-5 0',
open:'M13 4h7v7M20 4 10 14M10 5H5q-2 0-2 2v12q0 2 2 2h12q2 0 2-2v-5',
bolt:'M14 1 5 14h6l-1 9 9-13h-6Z',auto:'M3 8V5a2 2 0 0 1 2-2h3M16 3h3a2 2 0 0 1 2 2v3m0 8v3a2 2 0 0 1-2 2h-3M8 21H5a2 2 0 0 1-2-2v-3M7 12h10m-5-5v10',
check:'M5 12l4 5L19 6',queue:'M4 6h16M4 12h16M4 18h16',dots:'M5 12h.1M12 12h.1M19 12h.1'
});
const I=(name,size=20)=>'<svg aria-hidden="true" width="'+size+'" height="'+size+'" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.53" stroke-linecap="round" stroke-linejoin="round"><path d="'+(shapes[name]||shapes.doc)+'"/></svg>';
const $=s=>document.querySelector(s), $$=s=>Array.from(document.querySelectorAll(s));
const esc=t=>String(t??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));

