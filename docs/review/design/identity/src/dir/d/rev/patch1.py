"""Round 2, direction D: the generators' text and picture fixes, part 1 (gp_lib, gp_1). Run once from dir/d."""
from pathlib import Path
HERE = Path(__file__).resolve().parent.parent
def rep(t, old, new, n=1):
    assert t.count(old) >= 1, old[:70]
    return t.replace(old, new, n)

# ── gp_lib: numbers for the amber disc on the light theme, and a 1:1 picture of the tree ──
p = HERE / "gp_lib.py"; t = p.read_text()
assert "def amber_light" not in t
t += '''
def amber_light():
    """(fill worst, fill best, edge worst, edge on the pane) of the amber disc on every light surface it can sit on."""
    surf = [L["--bar"], L["--bg"], L["--panel"], L["--hover"], L["--selected"]] + STEPS["light"]["pane"][:2]
    f = [cr(L["--amber"], s) for s in surf]; e = [cr(L["--amber-edge"], s) for s in surf]
    def n(x): return f"{int(x * 100) / 100:.2f}".replace(".", ",")
    return n(min(f)), n(max(f)), n(min(e)), n(cr(L["--amber-edge"], L["--bg"]))
def tree_shot(key, cap):
    d, l = f"img/{key}/states-dark.webp", f"img/{key}/states-light.webp"
    return (f'<figure class="plain" style="width:264px"><img src="{d}" data-src-dark="{d}" data-src-light="{l}" alt="{esc(cap)}"{dims(d)} loading="lazy" '
            f'style="border:1px solid var(--line);border-radius:10px"><figcaption>{cap}</figcaption></figure>')
'''
p.write_text(t)

# ── gp_1 ──
p = HERE / "gp_1.py"; t = p.read_text()
t = rep(t, '''<div class="note"><p><b>Princípios em que se apoia:</b>''',
'''<div class="note"><p><b>O que a revisão independente encontrou nesta direção (20/12).</b> Três coisas que esta seção não dizia e agora diz.</p>
<p><b>1. Parada, ela parece um modelo pronto.</b> Sem nenhum agente chamando, a Direção D é grafite neutro, linhas finas, Inter e Geist Mono e um botão principal branco. É o que os geradores de app por IA entregam por padrão: o outro jeito de parecer “feito por IA”. O teste está em <a href="#d-s10">Custo e riscos</a>.</p>
<p><b>2. Diálogo, menu, seletor, aviso, dica e Ajustes ganharam uma pele, não um desenho.</b> Mudam cores, cantos e medidas; a estrutura dessas peças é a de hoje. A <a href="#r">seção 6</a> mostra essas peças desenhadas.</p>
<p><b>3. A regra das três cores muda o mapa de estados do <code>docs/hive.md</code>.</b> E numa aba a Direção D pura não distingue permissão, plano e pergunta. A lista completa do que muda está em <a href="#d-s9">O que muda</a>.</p>
<p>A Direção D fica na página como a opção “só contenção”: o mínimo de desenho, descrito como ele é.</p></div>
<div class="note"><p><b>Princípios em que se apoia:</b>''')
t = rep(t, '("states-window", "Todos os estados na árvore, com subagentes.")', '("states-window", "Os nove estados na árvore, com cinco subagentes; nenhum terminal aberto.")')
t = rep(t, 'crop2("states-window", 0, 36, 264, 620, "Os estados na árvore: projeto discreto, worktree em mono, agente em primeiro plano.")',
           'crop2("states-window", 0, 36, 264, 712, "Os nove estados na árvore: projeto discreto, worktree em mono, agente em primeiro plano.")')
t = rep(t, '''<p><b>Densidade igual à de hoje.</b> Nenhuma linha da árvore corta mais texto que na captura de hoje. As linhas têm 4 px de recuo para o canto arredondado, e o recuo foi descontado dos espaços internos.</p></div>''',
'''<p><b>Densidade igual à de hoje.</b> As alturas de linha não mudam. As linhas têm 4 px de recuo para o canto arredondado, e o recuo foi descontado dos espaços internos.</p>
<p><b>O tempo nunca é cortado.</b> Hoje, quando a segunda linha de um agente não cabe, o tempo vira “3…” ou some. Aqui o nome do estado e o tempo ficam sempre inteiros. Quem cede é a atividade; se ainda faltar espaço, o contexto (“ctx 23%”) sai da linha. Na árvore de 264 px isso acontece em três linhas, as de permissão, plano e pergunta, que têm os nomes mais longos. O nome do estado não é abreviado porque, nesta direção, é ele que diz qual dos três pedidos é.</p></div>''')
t = rep(t, "{cvd_tables()}\n<p><b>Daltonismo.</b>",
'''{amber_note()}
{cvd_tables()}
<p><b>Daltonismo.</b>''')
t = rep(t, "def s3():", '''def amber_note():
    f0, f1, e0, eb = amber_light()
    return (f'<p><b>O disco âmbar no tema claro depende da borda.</b> O preenchimento vivo (<code>{L["--amber"]}</code>) tem só {f0}:1 a {f1}:1 contra os fundos claros: sozinho não passaria do piso de 3:1. '
            f'Quem cumpre o piso é a borda de 1 px em âmbar escuro (<code>{L["--amber-edge"]}</code>): {eb}:1 no painel e {e0}:1 no pior caso, a linha selecionada. '
            f'A alternativa seria pintar o disco inteiro com o âmbar escuro; ele passaria sozinho, mas no claro viraria ocre.</p>')
def s3():''')
t = rep(t, 'crop(I + "/mono-geist-dark.webp", 272, 76, 560, 250, "Geist Mono 12,5 px, na captura do app.")',
           'crop(I + "/main-dark.webp", 272, 76, 560, 250, "Geist Mono 12,5 px: recorte da janela principal desta direção.")')
t = rep(t, '''<h4>Licenças</h4>''',
'''<p><b>Leitura honesta.</b> Inter e Geist Mono são hoje o par de letras mais comum em apps gerados por IA. Foram escolhidas pela medida (largura, pesos, números tabulares), mas o efeito na janela é o de um modelo pronto. A <a href="#r">seção 6</a> compara as letras com medidas na árvore de 264 px. Se você ficar com a Direção D, vale usar a letra que sair de lá.</p>
<h4>Licenças</h4>''')
p.write_text(t)
print("gp_lib, gp_1 ok")
