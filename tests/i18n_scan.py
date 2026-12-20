"""Сценарий для test_i18n: окно, вкладки и диалоги в выбранном языке; печатает русские строки, оставшиеся в английском."""
import os, sys, tempfile, time, re
os.environ["QT_QPA_PLATFORM"]="offscreen"
os.environ["SVINOPONOS_HOME"]=tempfile.mkdtemp()
os.environ["SVINOPONOS_LANG"]=sys.argv[1] if len(sys.argv)>1 else "en"
sys.path.insert(0,str(__import__("pathlib").Path(__file__).resolve().parent.parent))
from svinoponos import i18n
from svinoponos.config import Config, EFFICIENT
c=Config(); c.data["wizard_done"]=True
i18n.install(i18n.resolve(c.data.get("language","auto")))
from PyQt6.QtWidgets import *
from PyQt6.QtGui import QAction
app=QApplication([])
from svinoponos.ui import theme
from svinoponos.ui.main_window import MainWindow
from svinoponos.navigation import PlayerPose
theme.apply(app)
c.data["navigation"]["preset"]=EFFICIENT
w=MainWindow(c); w.resize(1480,900); w.show()
def pump(sec):
    t=time.time()
    while time.time()-t<sec: app.processEvents(); time.sleep(0.01)
t=time.time()
while w._plan is None and time.time()-t<15: pump(0.1)
first=w._plan.order[0]
pose=PlayerPose(first.x-120, first.y+80, 40.0, "surface","minimap"); w.on_pose(pose); pump(0.5)
cy=re.compile("[А-Яа-яЁё]")
found=set()
def scan():
    for wd in app.allWidgets():
        for fn in ("text","toolTip","windowTitle","placeholderText","title"):
            f=getattr(wd,fn,None)
            if f:
                try: v=f()
                except Exception: continue
                if isinstance(v,str) and cy.search(v): found.add((type(wd).__name__,fn,v[:120]))
        if isinstance(wd,QComboBox):
            for i in range(wd.count()):
                if cy.search(wd.itemText(i)) and not wd.property("i18n_skip"): found.add(("Combo","item",wd.itemText(i)))
        if isinstance(wd,QListWidget):
            for i in range(min(wd.count(),3)):
                if cy.search(wd.item(i).text()): found.add(("List","item",wd.item(i).text()[:100]))
        if isinstance(wd,QTableWidget):
            for i in range(wd.columnCount()):
                it=wd.horizontalHeaderItem(i)
                if it and cy.search(it.text()): found.add(("Table","h",it.text()))
            for i in range(wd.rowCount()):
                it=wd.verticalHeaderItem(i)
                if it and cy.search(it.text()): found.add(("Table","v",it.text()))
        for a in wd.actions():
            if cy.search(a.text()): found.add(("Action","text",a.text()))
        if isinstance(wd,QMenu):
            for a in wd.actions():
                if cy.search(a.text()): found.add(("MenuAction","text",a.text()))
scan()
w.grab().save('/tmp/i18n_en_map.png')
# вкладки
for i in range(w.tabs.count() if hasattr(w,"tabs") else 0):
    w.tabs.setCurrentIndex(i); pump(0.2); scan(); w.grab().save(f'/tmp/i18n_en_tab{i}.png')
    if cy.search(w.tabs.tabText(i)): found.add(("Tab","t",w.tabs.tabText(i)))
w.grab().save("/tmp/i18n_en_main.png")
# диалоги
from svinoponos.ui.progress import ProgressDialog
try:
    d=ProgressDialog(w.markers, w.profile, None, w)
except Exception as e: print("progress dlg",e); d=None
if d: d.show(); pump(0.3); scan(); d.grab().save("/tmp/i18n_en_progress.png"); d.close()
from svinoponos.ui.wizard import FirstRunWizard
try:
    wz=FirstRunWizard(w); wz.show(); pump(0.3); scan(); wz.grab().save("/tmp/i18n_en_wizard.png"); wz.close()
except Exception as e: print("wizard",e)
from svinoponos.ui.calibration import CalibrationDialog
try:
    cd=CalibrationDialog(w.config, w.locator, w); cd.show(); pump(0.3); scan(); cd.grab().save("/tmp/i18n_en_calib.png"); cd.close()
except Exception as e: print("calib",e)
found={x for x in found if x[2] not in ('Русский', 'Language / Язык')}
for f in sorted(found): print(f)
print("N",len(found))
w.close(); w._stop_plan()
