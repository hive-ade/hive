from common import *
def tipografia():
    return f'''<h3>Tipografia</h3>
<p>Entra <b>uma</b> fonte nova: a <b>Instrument Sans</b>, na interface, no lugar da IBM Plex Sans (que é a fonte de interface do Zed). A fonte monoespaçada não muda: nomes de worktree, caminhos, atalhos, o terminal e o editor continuam com a de hoje.</p>
<div class="toolbar"><span class="lbl">Amostra nos tamanhos reais da interface</span>{seg("#b-type")}</div>
<div id="b-type" data-mode="dark" class="spec type">
<div><span class="eyebrow">Interface: Instrument Sans, largura 90</span>
<div class="big">Fix the login redirect on Safari</div>
<div class="ln"><i>15 / 600 título</i><span style="font-size:15px;font-weight:600">No project open</span></div>
<div class="ln"><i>13 / 500 linha</i><span style="font-size:13px;font-weight:500">Rate-limit the login endpoint</span></div>
<div class="ln"><i>13 / 400 texto</i><span style="font-size:13px">Add a project to follow the agents running in its worktrees.</span></div>
<div class="ln"><i>12 / 500 botão</i><span style="font-size:12px;font-weight:500">Create worktree · Cancel · Open settings file</span></div>
<div class="ln"><i>11.5 / 600 estado</i><span style="font-size:11.5px;font-weight:600;color:var(--state-permission)">waiting for permission</span><span style="font-size:11.5px;color:var(--text-3)">3m · Editing src/auth/login.ts</span></div>
<div class="ln"><i>11.5 números</i><span style="font-size:11.5px;color:var(--text-2);font-variant-numeric:tabular-nums">ctx 23% · 42s · 1,234 · 11,111 · 80,808 · v0.37.1</span></div>
<div class="ln"><i>parecidos</i><span style="font-size:15px">0O 1lI 8B rn m · Il1| · ÁÉÍÕÇ áéíõç</span></div>
</div>
<div><span class="eyebrow">Monoespaçada: fica a de hoje (amostra em Hive Mono, que tem o desenho da IBM Plex Mono)</span>
<div class="bigm">feat-checkout ↑3 ↓1 +48 −2</div>
<div class="ln"><i>12.5 nome</i><span class="mono" style="font-size:12.5px">refactor-auth-session-store · main · fix-login</span></div>
<div class="ln"><i>12.5 campo</i><span class="mono" style="font-size:12.5px">.claude/worktrees/coupon-codes/</span></div>
<div class="ln"><i>10.5 atalho</i><span><kbd>⇧⌘N</kbd> <kbd>⌘,</kbd> <kbd>F8</kbd> <kbd>⌃Tab</kbd></span></div>
<div class="ln"><i>parecidos</i><span class="mono" style="font-size:15px">0O 1lI 8B {{}} [] () =&gt; != &lt;=</span></div>
</div>
<div style="grid-column:1/-1"><span class="eyebrow">Por que largura 90</span>
<div class="wd">
<div style="font-stretch:100%"><span style="font-size:11px;color:var(--text-3);font-variant-numeric:tabular-nums">100&nbsp; </span> Checkout: coupon field with server-side validation and tests</div>
<div style="font-stretch:90%"><span style="font-size:11px;color:var(--text-3);font-variant-numeric:tabular-nums">90&nbsp;&nbsp; </span> Checkout: coupon field with server-side validation and tests</div>
<div style="font-stretch:80%"><span style="font-size:11px;color:var(--text-3);font-variant-numeric:tabular-nums">80&nbsp;&nbsp; </span> Checkout: coupon field with server-side validation and tests</div>
</div>
<p style="font-size:12.5px;color:var(--text-2);margin:12px 0 0;max-width:80ch">A fonte tem um eixo de largura no próprio arquivo. Em 100 ela é larga, e os títulos longos cortam cedo na barra lateral de 264 px. Em 80 fica apertada. Em 90 cabe cerca de 9% a mais de texto por linha e o desenho continua aberto. É um arquivo só, de 57 KB.</p>
<p style="font-size:12.5px;color:var(--text-2);margin:8px 0 0;max-width:80ch"><b style="color:var(--text)">Onde a largura 90 falhou, e o conserto.</b> Na barra de status, em tela comum (1x), o segundo ponto de “v0.37.1” sumia: lia-se “v0.371”. A versão é um literal, como um nome de branch, e passa a usar a monoespaçada do app, em que cada ponto tem a sua casa. Conferi os outros números e sinais nas imagens em tamanho real: tempos (“3m”, “12m”, “42s”), “ctx 23%”, “↑3 ↓1”, “+4 −1” e “#12” se leem. É por causa da largura 90 que, nesta direção, o nome do estado, o tempo e o “ctx” cabem juntos em todas as nove linhas; nas outras direções, mais largas, não cabem.</p></div>
</div>
<p class="small"><b>O terminal e o editor não mudam:</b> Hive Mono, com as ligaduras e os ícones da decisão #55. O terminal é do agente; a identidade fica na moldura (P4).</p>
<p class="small"><b>Licença.</b> A Instrument Sans é livre, pela SIL Open Font License 1.1: pode ser embutida no app e redistribuída, com o texto da licença junto. © 2022 The Instrument Sans Project Authors, <a href="https://github.com/Instrument/instrument-sans">github.com/Instrument/instrument-sans</a>. Conferido na página de origem em 20/12/2026: OFL 1.1, eixo de largura 75–100, peso 400–700. Arquivo desta página: pacote <code>@fontsource-variable/instrument-sans</code> (só latim), com a licença em <code>fonts/LICENSE-instrument-sans.txt</code>.</p>'''
