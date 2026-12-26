#include "Workbench.h"
#include "LocalBridge.h"
#include <QJsonDocument>

#include <QAccessible>
#include <QApplication>
#include <QLineEdit>
#include <QCoreApplication>
#include <QCryptographicHash>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QImage>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QSGRendererInterface>
#include <QTimer>
#include <QVariantMap>
#include <cstdio>

namespace {
class Smoke final : public QObject {
public:
    Smoke(Workbench &studio, LocalBridge &bridge, QQuickWindow &window, const QDir &output)
        : QObject(&studio), studio_(studio), bridge_(bridge), window_(window), output_(output) {
        connect(&studio_, &Workbench::changed, this, [this] { advanceLater(); });
        connect(&bridge_, &LocalBridge::changed, this, [this] { advanceLater(); });
        QTimer::singleShot(600, this, [this] { advance(); });
        QTimer::singleShot(45000, this, [this] { fail("timeout"); });
    }
private:
    void advanceLater() {
        if (scheduled_) return;
        scheduled_ = true;
        QTimer::singleShot(150, this, [this] { scheduled_ = false; advance(); });
    }
    void fail(const char *reason) {
        const auto diagnostic = QStringLiteral("desktop smoke: %1 (stage %2, state %3, %4, source %5, %6, local bridge %7 [%8])\n")
            .arg(QString::fromUtf8(reason)).arg(stage_).arg(studio_.state()).arg(studio_.details())
            .arg(studio_.sourceState()).arg(studio_.sourceDetails()).arg(bridge_.status(), bridge_.startupDiagnostic());
        const auto bytes = diagnostic.toUtf8();
        std::fprintf(stderr, "%s", bytes.constData());
        QFile saved(output_.filePath("smoke-failure.txt"));
        if (saved.open(QIODevice::WriteOnly)) saved.write(bytes);
        QCoreApplication::exit(1);
    }
    bool capture(const char *name) {
        auto img = window_.grabWindow();
        if (img.isNull() || img.width() < 900 || img.height() < 650) return false;
        bool nonUniform = false;
        auto reference = img.pixel(0, 0);
        for (int y = 23; y < img.height() && !nonUniform; y += 31)
            for (int x = 23; x < img.width(); x += 29)
                if (img.pixel(x, y) != reference) { nonUniform = true; break; }
        return nonUniform && img.save(output_.filePath(QString::fromLatin1(name)));
    }
    bool buttonAccessible(const char *name) const {
        auto *object = window_.findChild<QObject *>(QString::fromLatin1(name));
        auto *iface = object ? QAccessible::queryAccessibleInterface(object) : nullptr;
        return iface && iface->isValid() && iface->role() == QAccessible::Button &&
               !iface->text(QAccessible::Name).isEmpty();
    }
    bool enterNamedPath(const char *trigger, const QString &path) {
        auto *button = window_.findChild<QObject *>(QString::fromLatin1(trigger));
        if (!button || !QMetaObject::invokeMethod(button, "clicked")) return false;
        QLineEdit *field = nullptr;
        for (auto *widget : QApplication::topLevelWidgets()) {
            if (widget->objectName() == "pathOperationDialog" && widget->isVisible()) {
                field = widget->findChild<QLineEdit *>("operationPathInput");
                break;
            }
        }
        auto *iface = field ? QAccessible::queryAccessibleInterface(field) : nullptr;
        if (!iface || iface->role() != QAccessible::EditableText || iface->text(QAccessible::Name).isEmpty() ||
            !iface->editableTextInterface()) return false;
        if (QString::fromLatin1(trigger) == "exportTimelineButton") {
            const auto image = field->window()->grab();
            if (image.isNull() || !image.save(output_.filePath("export-path.png"))) return false;
        }
        field->setText(path);
        QTest::keyClick(field, Qt::Key_Return);
        return true;
    }
    QByteArray sha(const QString &path) const {
        QFile file(path);
        if (!file.open(QIODevice::ReadOnly)) return {};
        QCryptographicHash digest(QCryptographicHash::Sha256);
        return digest.addData(&file) ? digest.result() : QByteArray{};
    }
    QObject *object(const char *name) const {
        return window_.findChild<QObject *>(QString::fromLatin1(name));
    }
    bool click(const char *name) const {
        auto *target = object(name);
        return target && target->property("enabled").toBool() && QMetaObject::invokeMethod(target, "clicked");
    }
    bool review(const QByteArray &json) const {
        auto *field = object("localActionInput");
        return field && field->setProperty("text", QString::fromUtf8(json)) && click("reviewLocalAction");
    }
    QJsonObject response() const { return QJsonDocument::fromJson(bridge_.response().toUtf8()).object(); }
    void advance() {
        if (studio_.busy()) return;
        const auto first = output_.filePath("verified.mp4");
        const auto cancelled = output_.filePath("cancelled.mp4");
        switch (stage_) {
        case 0:
            if (!window_.isExposed()) { advanceLater(); return; }
            if (studio_.safeMode() && window_.rendererInterface()->graphicsApi() != QSGRendererInterface::Software) {
                fail("requested software interface did not start"); return;
            }
            studio_.setLanguage("en"); ++stage_; advanceLater(); break;
        case 1:
            if (!capture("home-en.png")) { fail("English first window blank or unavailable"); return; }
            if (!buttonAccessible("newTimelineButton")) { fail("new project button is missing from the accessibility tree"); return; }
            if (!output_.mkdir("project")) { fail("could not reserve a new project directory"); return; }
            studio_.setLanguage("es"); ++stage_; advanceLater(); break;
        case 2:
            if (!capture("home-es.png") || sha(output_.filePath("home-en.png")) == sha(output_.filePath("home-es.png"))) {
                fail("changing the UI language did not change the first window"); return;
            }
            ++stage_;
            if (!enterNamedPath("newTimelineButton", output_.filePath("project"))) {
                fail("the new project path could not be entered through a named keyboard control"); return;
            }
            if (!studio_.busy()) advanceLater();
            break;
        case 3:
            if (studio_.state() != Workbench::Ready || studio_.frames() != 48 || !studio_.hasAudio() || !studio_.hasCaptions()) {
                fail("could not open the bilingual example fixture"); return;
            }
            if (!capture("editor-2d.png")) { fail("could not capture the editor"); return; }
            ++stage_; studio_.seek(12); break;
        case 4:
            if (studio_.frame() != 12 || studio_.previewImage().isEmpty() || !capture("editor-3d.png")) {
                fail("the 3D preview frame did not render"); return;
            }
            if (!buttonAccessible("splitTimelineButton") || !buttonAccessible("exportTimelineButton")) {
                fail("editing or export button is missing from the accessibility tree"); return;
            }
            if (auto *split = window_.findChild<QQuickItem *>("splitTimelineButton")) {
                auto *input = window_.findChild<QObject *>("splitFrameInput");
                if (!input || !input->setProperty("value", 8)) { fail("split frame field is missing"); return; }
                split->forceActiveFocus(Qt::TabFocusReason);
                if (!split->hasActiveFocus()) { fail("split button cannot take keyboard focus"); return; }
                ++stage_;
                QTest::keyClick(&window_, Qt::Key_Space);
                if (!studio_.busy()) advanceLater();
            } else { fail("could not locate the split button"); return; }
            break;
        case 5:
            if (studio_.state() != Workbench::Ready || studio_.clips().size() != 4 || studio_.frames() != 48 ||
                studio_.clips().at(1).toMap().value("count").toInt() != 8) {
                fail("the validated edit did not persist"); return;
            }
            ++stage_;
            if (!enterNamedPath("exportTimelineButton", first)) {
                fail("the export path could not be entered through a named keyboard control"); return;
            }
            if (!studio_.busy()) advanceLater();
            break;
        case 6:
            savedSha_ = sha(first);
            if (studio_.state() != Workbench::Exported || savedSha_.isEmpty() || studio_.progress() != 48 || !capture("exported.png")) {
                fail("validated MP4 was not exported"); return;
            }
            if (auto *dialog = window_.findChild<QObject *>("renderDialog");
                !dialog || !QMetaObject::invokeMethod(dialog, "close")) { fail("could not close render dialog"); return; }
            ++stage_; studio_.exportMp4(QUrl::fromLocalFile(first)); break;
        case 7:
            if (studio_.state() != Workbench::InvalidOutput || sha(first) != savedSha_) {
                fail("an existing output was not preserved"); return;
            }
            ++stage_; studio_.exportMp4(QUrl::fromLocalFile(cancelled)); studio_.cancel(); break;
        case 8:
            if (studio_.state() != Workbench::Stopped || QFileInfo::exists(cancelled) || sha(first) != savedSha_ ||
                !output_.entryList({".tramavelo-export-*"}, QDir::Hidden | QDir::Dirs).isEmpty()) {
                fail("cancelling an export did not clean up or preserve the prior output"); return;
            }
            if (!buttonAccessible("playTimelinePreview")) { fail("playback button lacks an accessibility role or name"); return; }
            if (auto *button = window_.findChild<QQuickItem *>("playTimelinePreview")) {
                button->forceActiveFocus(Qt::TabFocusReason);
                if (!button->hasActiveFocus()) { fail("playback button cannot take keyboard focus"); return; }
                ++stage_;
                QTest::keyClick(&window_, Qt::Key_Space);
                if (!studio_.busy()) advanceLater();
            } else { fail("could not locate the playback button"); return; }
            break;
        case 9:
            if (!studio_.playing()) { fail("timed CPU preview never started"); return; }
            if (studio_.frame() < 15) { advanceLater(); return; }
            if (!capture("timeline-playing.png")) { fail("could not capture timed preview"); return; }
            ++stage_;
            studio_.stopPreview();
            break;
        case 10:
            if (studio_.playing() || studio_.state() != Workbench::Ready || studio_.frame() < 15) {
                fail("stopping timed preview did not keep the frame"); return;
            }
            if (!buttonAccessible("sourcePreviewButton")) { fail("3D source tool lacks an accessibility role or name"); return; }
            if (auto *button = window_.findChild<QObject *>("sourcePreviewButton");
                !button || !QMetaObject::invokeMethod(button, "clicked")) {
                fail("could not open the 3D source tool"); return;
            }
            ++stage_; advanceLater(); break;
        case 11:
            if (!buttonAccessible("renderSourceButton")) { fail("3D render button lacks an accessibility role or name"); return; }
            if (auto *button = window_.findChild<QQuickItem *>("renderSourceButton")) {
                button->forceActiveFocus(Qt::TabFocusReason);
                if (!button->hasActiveFocus()) { fail("3D render button cannot take keyboard focus"); return; }
                ++stage_;
                QTest::keyClick(&window_, Qt::Key_Space);
                if (!studio_.busy()) advanceLater();
            } else { fail("could not locate the 3D render button"); return; }
            break;
        case 12:
            if (studio_.sourceImage().isEmpty() || !studio_.sourceBackend().endsWith(" / 0") ||
                studio_.sourceBackend().contains("gpu", Qt::CaseInsensitive) || !capture("source-3d-cpu.png")) {
                fail("source preview did not report actual CPU paths"); return;
            }
            if (auto *dialog = window_.findChild<QObject *>("sourcePreviewDialog");
                !dialog || !QMetaObject::invokeMethod(dialog, "close")) {
                fail("could not close 3D source preview"); return;
            }
            if (auto *button = window_.findChild<QObject *>("aiChatButton");
                !button || !QMetaObject::invokeMethod(button, "clicked")) {
                fail("could not open the opt-in chat panel"); return;
            }
            ++stage_; advanceLater(); break;
        case 13:
            if (!capture("optional-chat.png")) { fail("could not capture the opt-in chat panel"); return; }
            if (bridge_.active() || bridge_.ready()) { fail("bridge launched without consent"); return; }
            if (!object("chatSections") || !object("chatSections")->setProperty("currentIndex", 1) ||
                !output_.mkdir("bridge-output")) { fail("could not set up local tools smoke test"); return; }
            ++stage_; advanceLater(); break;
        case 14:
            if (!englishCapture_) {
                if (studio_.language() == "es") { studio_.setLanguage("en"); advanceLater(); return; }
                if (!capture("local-bridge-off-en.png")) { fail("could not capture English local actions"); return; }
                englishCapture_ = true;
                studio_.setLanguage("es"); advanceLater(); return;
            }
            sourceSha_ = sha(studio_.localProjectPath());
            if (sourceSha_.isEmpty() || !capture("local-bridge-off.png") ||
                !enterNamedPath("localAllowButton", output_.filePath("bridge-output"))) {
                fail("local bridge consent control failed"); return;
            }
            ++stage_; advanceLater(); break;
        case 15:
            if (!bridge_.ready()) { if (bridge_.active()) { advanceLater(); return; } fail("local bridge did not initialize"); return; }
            if (!review(R"({"name":"timeline_edit","arguments":{"operation":"split","clip":0,"at":2}})")) {
                fail("could not review a scoped edit"); return;
            }
            ++stage_; advanceLater(); break;
        case 16:
            if (bridge_.proposedAction().isEmpty() || !bridge_.response().isEmpty() || bridge_.waiting() ||
                !capture("local-bridge-review.png") || !click("runLocalAction")) {
                fail("local edit ran without approval, or approval could not be applied"); return;
            }
            ++stage_; advanceLater(); break;
        case 17:
            if (bridge_.waiting()) { advanceLater(); return; }
            if (response().value("revision").toInt() != 2 || sha(studio_.localProjectPath()) != sourceSha_ ||
                !review(R"({"name":"render_start","arguments":{}})") || !click("runLocalAction")) {
                fail("local edit did not stay in the working copy or render did not start"); return;
            }
            ++stage_; advanceLater(); break;
        case 18:
            if (bridge_.waiting()) { advanceLater(); return; }
            if (bridge_.lastJob() != 1 || !review(R"({"name":"render_status","arguments":{"job":1}})") ||
                !click("runLocalAction")) { fail("local render progress was unavailable"); return; }
            ++stage_; advanceLater(); break;
        case 19:
            if (bridge_.waiting()) { advanceLater(); return; }
            if (response().value("state") == "running") { --stage_; advanceLater(); return; }
            if (response().value("state") != "verified" ||
                !review(R"({"name":"export_mp4","arguments":{"job":1,"name":"review.mp4"}})") ||
                !click("runLocalAction")) { fail("local render did not verify"); return; }
            ++stage_; advanceLater(); break;
        case 20:
            if (bridge_.waiting()) { advanceLater(); return; }
            if (!response().value("verified").toBool() || sha(output_.filePath("bridge-output/review.mp4")).isEmpty() ||
                sha(studio_.localProjectPath()) != sourceSha_ || !capture("local-bridge-result.png") ||
                !object("aiChatDialog") || !QMetaObject::invokeMethod(object("aiChatDialog"), "close")) {
                fail("verified local result or automatic session closure was unavailable"); return;
            }
            ++stage_; advanceLater(); break;
        case 21:
            if (bridge_.active()) { advanceLater(); return; }
            if (bridge_.ready() || !bridge_.response().isEmpty()) { fail("closed chat kept a local session alive"); return; }
            ++stage_;
            std::printf("desktop smoke: %s; locale switch, edit, verified export, cancellation and scoped MCP consent passed\n",
                qPrintable(QGuiApplication::platformName()));
            QCoreApplication::quit(); break;
        default: break;
        }
    }
    Workbench &studio_;
    LocalBridge &bridge_;
    QQuickWindow &window_;
    QDir output_;
    QByteArray savedSha_, sourceSha_;
    int stage_ = 0;
    bool scheduled_ = false;
    bool englishCapture_ = false;
};
}

bool startSmoke(Workbench &studio, LocalBridge &bridge, QQuickWindow &window, const QString &path) {
    const QDir dest(path);
    if (!dest.exists() || !dest.isEmpty(QDir::AllEntries | QDir::Hidden | QDir::System | QDir::NoDotAndDotDot)) return false;
    new Smoke(studio, bridge, window, dest);
    return true;
}
