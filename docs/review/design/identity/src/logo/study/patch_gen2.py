"""One-off: the second half of the round-2 rewrite of gen_logo.py (look-alike table, rasters, the section's text)."""
from pathlib import Path
p = Path(__file__).resolve().parent.parent.parent / "gen_logo.py"; t = p.read_text()
t = t.replace('    extra = anel_extra() if key == "anel" else ""\n', '    extra = ""\n')

# ── look-alike table: the fixed Anel and H-sinal ──
a = t.index("LOOK = ["); b = t.index('HTML = f\'\'\'<!-- status: ok -->')
t = t[:a] + r'''LOOK = [
 ("Hive.com", "Quadrado laranja com três barras empilhadas", "longe", "longe"),
 ("Apache Hive", "Abelha-elefante amarela", "longe", "longe"),
 ("HiveMQ", "Círculo amarelo com uma abelha preta", "longe", "longe"),
 ("Honeycomb.io", "Punhado de hexágonos coloridos", "parente", "longe"),
 ("Bumble", "Hexágono amarelo com três barras", "parente", "longe"),
 ("beehiiv · Hive Home", "Colmeia de faixas empilhadas", "longe", "longe"),
 ("Zed", "Um “Z” quadrado, azul", "longe", "longe"),
 ("HashiCorp", "Um H preto dentro de um contorno de hexágono", "parente", "parente"),
 ("Chainlink", "Um contorno grosso de hexágono, azul (citado de memória, sem busca nova)", "parente", "longe"),
 ("HackerRank", "Um H ao lado de um retângulo verde", "longe", "parente"),
 ("Cursor", "Um cubo com silhueta de hexágono", "parente", "longe"),
 ("Anel de carregamento", "Traços iguais em volta de um centro, girando", "longe", "longe"),
 ("Outros ícones genéricos", "Porca sextavada · “atualizar” · “centralizar”", "parente", "parente"),
]
def lookalike():
    cls = {"longe": "own", "parente": "near", "perto": "same"}
    rows = "".join(f'<tr><td><b>{n}</b></td><td>{d}</td>' + "".join(f'<td><span class="verdict {cls[v]}">{v}</span></td>' for v in (a, b)) + "</tr>" for n, d, a, b in LOOK)
    return f'<div class="tablewrap"><table><tr><th>Marca</th><th>O desenho dela</th><th>Anel consertado</th><th>H‑sinal</th></tr>{rows}</table></div>'

def raster():
    """1x pictures (pixel honest). The Anel's are in logo/anel_figs.py (raster2.html, shot by logo/raster2.sh);
    this keeps the alternative's menu bar strip and 32/16 px icon (raster.html)."""
    A.raster_html()
    h = '<!doctype html><meta charset="utf-8"><style>body{margin:0;background:#888}.mb{display:inline-flex;gap:12px;padding:5px 10px;align-items:center}.l{background:#e4e2ea}.d{background:#24222c}.px{display:inline-flex;gap:8px;align-items:center;padding:8px}svg{display:block}</style>'
    for k in ("hsinal",):
        for m, ink in (("light", "#1b1b1f"), ("dark", "#f2f1f6")):
            cols = {} if m == "light" else {"permission": "#f0b429", "you": "#ff9a4d", "error": "#ff6b5e"}
            xs = ""
            for st in F.SLOT:
                s = F.menubar(k, st, ink)
                if st in cols: s = s.replace(F.SLOT[st][1], cols[st])
                xs += s
            h += f'<div><div class="mb {m[0]}" id="{k}-mb-{m}">{xs}</div></div>'
        h += f'<div><div class="px l" id="{k}-px">{F.appicon(k, "default", 32, uid="r32")}{F.appicon(k, "default", 16, uid="r16")}</div></div>'
    (SRC / "logo" / "raster.html").write_text(h)

''' + t[b:]

# ── the section's text ──
a = t.index("HTML = f'''<!-- status: ok -->"); b = t.index('if __name__ == "__main__":')
HTML = r"""HTML = f'''<!-- status: ok -->
<header><span class="num">3 · Logo</span><h2>A marca: o Anel, consertado</h2>
<p class="sub">Dezesseis conceitos desenhados de verdade. Você escolheu o <b>Anel</b> por enquanto (20/12). Uma revisão independente mostrou que, do jeito que eu o entreguei, ele se lia como um anel de carregamento e contrariava a própria regra. Esta seção mostra o conserto: o desenho, a regra, a barra de menus e o Dock nas medidas de verdade. A marca vale para qualquer direção.</p></header>

<h3>3.1 O que a marca tem de fazer</h3>
<div class="grid g3">
  <div class="card flat"><h4>Dizer o que o Hive é</h4><p>Muitos agentes, e um chamando. Ou: alguém que observa. Não “abelha”, não “mel”, não “inteligência artificial”.</p></div>
  <div class="card flat"><h4>Viver a 16 px</h4><p>O lugar em que você mais vê o logo é a barra de menus, com um ícone de 18 pontos. Lá ele também avisa quando um agente precisa de você.</p></div>
  <div class="card flat"><h4>Não ser mais um favo</h4><p>O que já tem dono é o <b>favo</b> (vários hexágonos juntos), o hexágono fechado como logo, a abelha e o amarelo sobre preto. O que pode ser do Hive é mais estreito: <b>uma célula só, com uma parede solta e acesa</b>, e a família de estados desenhada sobre ela.</p></div>
</div>

<h3>3.2 Dezesseis conceitos</h3>
<p>Cada um aparece grande e nos tamanhos de 32 e 16 px, sobre escuro e sobre claro. O tamanho pequeno é o teste que mais elimina.</p>
{sheet()}

<h3>3.3 O Anel, consertado</h3>
{anel_fixed()}

<h3>3.4 Alternativa guardada</h3>
<p class="small">O “H de caixas” saiu daqui: nasceu com a direção C, que você descartou, e fica só na folha do item 3.2.</p>
<details class="discarded" style="border-style:solid"><summary>H‑sinal — a que eu tinha recomendado antes da sua escolha</summary>{finalist("hsinal")}</details>

<h3>3.5 Com quem cada uma se parece</h3>
<p>Comparei o Anel consertado e a alternativa com as marcas que você citou e com as que a pesquisa da primeira rodada mostrou. “Parente” quer dizer: usa a mesma ideia, mas ninguém confundiria. “Perto” quer dizer: alguém pode confundir numa olhada.</p>
{lookalike()}
<p class="small">O que mudou nesta tabela: com as paredes unidas, o Anel deixou de estar “perto” do anel de carregamento. Em troca ficou mais parente dos contornos de hexágono (HashiCorp, Chainlink, a porca sextavada): o que o separa deles é a parede solta e âmbar.</p>
<div class="note warn"><p><b>Isto não é uma liberação jurídica.</b> É uma comparação visual feita por mim. As buscas na web são da primeira rodada (“anel hexagonal de seis segmentos”, “duas barras e um ponto no meio”); para o desenho consertado (“contorno de hexágono com um lado solto”) <b>não fiz busca nova</b>. Antes de divulgar a marca, vale uma busca de marca registrada de verdade.</p></div>

<h3>3.6 O que muda no app, e quanto custa</h3>
<ul>
  <li><b>Ícone do app</b> (cerca de 2 pontos, tarefa própria): <code>src-tauri/icons/icon.svg</code> e as duas camadas em <code>AppIcon.icon/Assets/</code> (hoje <code>cells.svg</code> e <code>lit.svg</code>), mais o degradê do fundo no <code>icon.json</code>. <code>bun tauri icon</code> gera os PNG, o <code>.icns</code> e o <code>.ico</code>; o <code>Assets.car</code> é compilado pelo <code>actool</code> do Xcode 26 num runner do GitHub, porque este Mac não tem Xcode. É o caminho que a tarefa 18.44 deixou escrito.</li>
  <li><b>Ícone da barra de menus</b> (cerca de 2 pontos, na passada 33.3): <code>src-tauri/src/tray.rs</code> desenha o ícone por código (36×36 px). Entra o desenho novo, com a parede solta, e os testes dele. A regra de cor não muda.</li>
  <li><b>Barra de título e “Sobre”</b> (cerca de 1 ponto, na passada 33.3): o ícone sai da barra de título (<code>src/shell/TitleBar.tsx</code>) e a tela “Sobre” e as imagens do README ganham a marca nova.</li>
</ul>
<p><b>Total: cerca de 5 pontos</b>, 3 deles dentro da passada 33.3 e 2 numa tarefa própria para o ícone do app.</p>
<div class="tablewrap"><table>
<tr><th>Decisão</th><th>O que acontece com ela</th></tr>
<tr><td><b>18.44</b> — o logo de sete células, com a de cima à direita acesa</td><td><b>Muda:</b> a marca passa a ser uma célula só, com a parede de cima à direita solta e acesa.</td></tr>
<tr><td><b>30.11</b> — “o ícone da barra de menus é um hexágono só, de novo”</td><td><b>Muda o desenho:</b> continua um hexágono só, agora com a sexta parede solta.</td></tr>
<tr><td><b>18.5</b> — “quero que esse mesmo ícone apenas mude de cor”</td><td><b>Fica como está</b> na minha recomendação (a marca inteira muda de cor). Só muda se você escolher as células de estado na barra de menus (linha 4 da comparação).</td></tr>
<tr><td>O ícone ao lado da palavra “Hive” na barra de título</td><td><b>Sai.</b> Não achei no <code>docs/hive.md</code> uma decisão que peça esse ícone; não conferi o protótipo.</td></tr>
</table></div>
'''
"""
t = t[:a] + HTML + t[b:]
p.write_text(t)
print("patched")
