#include "LocalBridge.h"
#include "Workbench.h"

#include <QCoreApplication>
#include <QDir>
#include <QFileInfo>
#include <QJsonDocument>
#include <QProcessEnvironment>
#include <QSet>

namespace {
constexpr qsizetype maxMessage = 64 * 1024;
constexpr auto protocol = "2025-11-25";
const QSet<QString> actions{"project_inspect", "scene_validate", "timeline_edit"
#ifdef TRAMAVELO_DESKTOP_NATIVE_MEDIA
                            , "render_start", "render_status", "render_cancel", "export_mp4"
#endif
};
}

LocalBridge::LocalBridge(Workbench &studio) : studio_(studio) {
    limit_.setSingleShot(true);
    connect(&studio_, &Workbench::changed, this, &LocalBridge::changed);
    connect(&studio_, &Workbench::projectChanged, this, &LocalBridge::stop);
    connect(&limit_, &QTimer::timeout, this, [this] {
        if (stopping_) process_.kill();
        else { stop(); report(tr("The local action timed out; the session was stopped.")); }
    });
    connect(&process_, &QProcess::started, this, [this] {
        if (stopping_) { process_.closeWriteChannel(); return; }
        pending_ = ++nextId_;
        send({{"jsonrpc", "2.0"}, {"id", pending_}, {"method", "initialize"},
              {"params", QJsonObject{{"protocolVersion", protocol}, {"capabilities", QJsonObject{}},
                                     {"clientInfo", QJsonObject{{"name", "tramavelo-desktop"}, {"version", "1"}}}}}});
    });
    connect(&process_, &QProcess::readyReadStandardOutput, this, &LocalBridge::consume);
    // Keep only bounded startup diagnostics. Raw engine output never becomes chat data.
    connect(&process_, &QProcess::readyReadStandardError, this, [this] {
        const auto err = process_.readAllStandardError();
        if (!ready_ && engineErrors_.size() < 2048) engineErrors_ += err.left(2048 - engineErrors_.size());
    });
    connect(&process_, &QProcess::finished, this, [this](int code, QProcess::ExitStatus exit) {
        limit_.stop();
        const bool intended = stopping_;
        if (!ready_ && !intended) {
            const auto err = engineErrors_ + process_.readAllStandardError().left(2048);
            for (const char *tag : {"scope_denied", "project_scope_unavailable", "output_scope_unavailable",
                                    "scope_check_failed", "invalid_scope", "working_folder_unavailable",
                                    "project_read_denied", "project_asset_denied", "project_snapshot_failed",
                                    "invalid_project", "budget_exceeded", "io_error"}) {
                if (err.startsWith(QByteArray("error: ") + tag + ':')) { startupDiagnostic_ = QString::fromLatin1(tag); break; }
            }
            if (startupDiagnostic_.isEmpty()) startupDiagnostic_ = QStringLiteral("engine_exit_%1").arg(code);
        }
        stopping_ = ready_ = false;
        pending_ = 0;
        scratch_.reset();
        report(intended ? tr("Local session closed.") : code != 0 || exit != QProcess::NormalExit
               ? tr("The local session could not run. Check the selected folders and project.") : tr("Local session ended."));
    });
    connect(&process_, &QProcess::errorOccurred, this, [this](QProcess::ProcessError error) {
        if (error == QProcess::FailedToStart) {
            limit_.stop(); pending_ = 0; stopping_ = ready_ = false; scratch_.reset();
            startupDiagnostic_ = QStringLiteral("process_start_failed");
            report(tr("The local bridge could not start."));
        }
    });
}

LocalBridge::~LocalBridge() {
    limit_.stop();
    disconnect(&process_, nullptr, this, nullptr);
    if (active()) {
        process_.closeWriteChannel();
        if (!process_.waitForFinished(700)) { process_.kill(); process_.waitForFinished(700); }
    }
}

bool LocalBridge::projectAvailable() const {
    return studio_.hasProject() && !studio_.busy() && !studio_.playing();
}

void LocalBridge::report(const QString &message) {
    status_ = message;
    emit changed();
}

void LocalBridge::start(const QUrl &output) {
    if (active() || !projectAvailable()) return;
    if (!output.isLocalFile() || !QFileInfo(output.toLocalFile()).isDir() || QFileInfo(output.toLocalFile()).isSymLink()) {
        report(tr("Choose an existing folder on this computer, not a link."));
        return;
    }
    scratch_ = std::make_unique<QTemporaryDir>(QDir::tempPath() + "/tramavelo-local-XXXXXX");
    if (!scratch_->isValid()) { scratch_.reset(); report(tr("Could not create a private local working folder.")); return; }
    reviewed_ = {}; incoming_.clear(); response_.clear(); proposed_.clear();
    engineErrors_.clear(); startupDiagnostic_.clear();
    pending_ = nextId_ = lastJob_ = 0;
    stopping_ = ready_ = false;
    QProcessEnvironment env;
    const auto system = QProcessEnvironment::systemEnvironment();
    for (const char *name : {"SystemRoot", "WINDIR"}) {
        if (system.contains(name)) env.insert(name, system.value(name));
    }
#ifdef Q_OS_WIN
    const auto windows = QDir(env.value("SystemRoot", env.value("WINDIR")));
    env.insert("PATH", windows.filePath("System32") + ';' + windows.absolutePath());
#else
    env.insert("PATH", "/usr/bin:/bin");
#endif
    for (const char *name : {"TMPDIR", "TMP", "TEMP"}) env.insert(name, scratch_->path());
    process_.setProcessEnvironment(env);
    process_.setWorkingDirectory(scratch_->path());
    const QDir app(QCoreApplication::applicationDirPath());
#ifdef Q_OS_WIN
    const auto executable = app.filePath("tramavelo-engine.exe");
#else
    const auto executable = app.filePath("tramavelo-engine");
#endif
    process_.start(executable, {"mcp", "--authorize-local", "--project", studio_.localProjectPath(),
                                "--output", output.toLocalFile()});
    limit_.start(10000);
    report(tr("Opening a local-only session…"));
}

void LocalBridge::stop() {
    reviewed_ = {}; proposed_.clear(); response_.clear(); lastJob_ = 0;
    if (!active() || stopping_) { emit changed(); return; }
    ready_ = false;
    stopping_ = true;
    process_.closeWriteChannel();
    limit_.start(1500);
    report(tr("Closing the local session…"));
}

bool LocalBridge::review(const QString &raw) {
    clearReview();
    if (!ready_ || waiting()) return false;
    const auto bytes = raw.toUtf8();
    const auto body = QJsonDocument::fromJson(bytes.size() <= 8192 ? bytes : QByteArray{}).object();
    if (body.size() != 2 || !actions.contains(body.value("name").toString()) || !body.value("arguments").isObject()) {
        report(tr("Use one local action with a tool name and an arguments object."));
        return false;
    }
    reviewed_ = body;
    proposed_ = QString::fromUtf8(QJsonDocument(body).toJson(QJsonDocument::Indented));
    report(tr("Review the local action before running it."));
    return true;
}

void LocalBridge::clearReview() {
    reviewed_ = {}; proposed_.clear();
    emit changed();
}

void LocalBridge::executeReviewed() {
    if (!ready_ || waiting() || reviewed_.isEmpty()) return;
    const auto exact = reviewed_;
    reviewed_ = {}; proposed_.clear();
    pending_ = ++nextId_;
    send({{"jsonrpc", "2.0"}, {"id", pending_}, {"method", "tools/call"}, {"params", exact}});
    limit_.start(10000);
    report(tr("Running the approved action locally…"));
}

void LocalBridge::send(QJsonObject message) {
    process_.write(QJsonDocument(message).toJson(QJsonDocument::Compact) + '\n');
}

void LocalBridge::consume() {
    auto chunk = process_.readAllStandardOutput();
    if (stopping_) return;
    incoming_ += chunk;
    if (incoming_.size() > maxMessage) { stop(); return; }
    const auto end = incoming_.indexOf('\n');
    if (end < 0) return;
    const auto msg = QJsonDocument::fromJson(incoming_.left(end)).object();
    incoming_.remove(0, end + 1);
    if (msg.value("jsonrpc") != "2.0" || pending_ == 0 || msg.value("id").toInteger(-1) != pending_ || !incoming_.isEmpty()) {
        stop(); return;
    }
    limit_.stop();
    pending_ = 0;
    const auto result = msg.value("result").toObject();
    if (!ready_) {
        if (result.value("protocolVersion") != protocol) { stop(); return; }
        send({{"jsonrpc", "2.0"}, {"method", "notifications/initialized"}});
        ready_ = true;
        report(tr("Local session ready. Nothing here is sent to the AI provider."));
        return;
    }
    const auto object = result.value("structuredContent").toObject();
    if (object.isEmpty()) { report(tr("The bridge did not return a valid action result.")); return; }
    if (object.value("job").toInteger() > 0) lastJob_ = object.value("job").toInteger();
    response_ = QString::fromUtf8(QJsonDocument(object).toJson(QJsonDocument::Indented));
    report(result.value("isError").toBool() ? tr("The local action was declined.") : tr("Local action returned a result."));
}
