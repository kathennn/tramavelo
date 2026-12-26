#include "Workbench.h"

#include <QCoreApplication>
#include <QDir>
#include <QDirIterator>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QLocale>
#include <QProcessEnvironment>
#include <QSaveFile>
#include <QSettings>
#include <QStandardPaths>
#include <QTemporaryFile>
#include <QUuid>
#include <algorithm>
#include <filesystem>

namespace {
constexpr qsizetype maxJson = 1 << 20;
constexpr qsizetype maxLog = 32 << 10;
QString id() { return QUuid::createUuid().toString(QUuid::WithoutBraces); }
#ifndef TRAMAVELO_DESKTOP_NATIVE_MEDIA
QString mediaTool(const QString &name) {
    QStringList paths;
    for (const QString &candidate : qEnvironmentVariable("PATH").split(QDir::listSeparator())) {
        if (!candidate.isEmpty() && QDir::isAbsolutePath(candidate)) paths.append(candidate);
    }
#ifdef Q_OS_MACOS
    // Apps launched from Finder do not inherit the user's shell profile.
    paths << "/opt/homebrew/bin" << "/usr/local/bin";
#endif
    if (paths.empty()) return {};
    return QStandardPaths::findExecutable(name, paths);
}
#endif
std::filesystem::path nativePath(const QString &path) {
#ifdef Q_OS_WIN
    return std::filesystem::path(path.toStdWString());
#else
    return std::filesystem::path(QFile::encodeName(path).toStdString());
#endif
}
QByteArray snapshot(const QString &path) {
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly)) return {};
    const auto bytes = file.read(maxJson + 1);
    return bytes.size() <= maxJson ? bytes : QByteArray{};
}
}

Workbench::Workbench(bool safeMode, QObject *parent) : QObject(parent), safeMode_(safeMode) {
    language_ = QSettings().value("language").toString();
    if (language_ != "es" && language_ != "en")
        language_ = QLocale::system().language() == QLocale::Spanish ? "es" : "en";
    playbackTimer_.setInterval(15);
    playbackTimer_.setTimerType(Qt::PreciseTimer);
    connect(&playbackTimer_, &QTimer::timeout, this, &Workbench::watchPreview);
    connect(&process_, &QProcess::readyReadStandardOutput, this, [this] {
        stdout_ += process_.readAllStandardOutput().left(maxJson - stdout_.size());
    });
    connect(&process_, &QProcess::readyReadStandardError, this, &Workbench::readProgress);
    connect(&process_, &QProcess::started, this, [this] { if (canceled_) cancel(); });
    connect(&process_, &QProcess::finished, this, [this](int code, QProcess::ExitStatus status) {
        finish(code == 0 && status == QProcess::NormalExit);
    });
    connect(&process_, &QProcess::errorOccurred, this, [this](QProcess::ProcessError error) {
        if (error == QProcess::FailedToStart) {
            stderr_ = process_.errorString().toUtf8();
            finish(false);
        }
    });
}
Workbench::~Workbench() {
    disconnect(&process_, nullptr, this, nullptr);
    if (process_.state() != QProcess::NotRunning) {
        cancel();
        if (!process_.waitForFinished(1500)) { process_.kill(); process_.waitForFinished(1500); }
    }
    cleanJob();
}
QString Workbench::projectName() const { return QFileInfo(project_).completeBaseName(); }
void Workbench::setLanguage(const QString &code) {
    if ((code != "en" && code != "es") || language_ == code) return;
    language_ = code;
    QSettings().setValue("language", code);
    emit languageChanged();
}
QString Workbench::pathFor(const QString &name) const {
    const QDir app(QCoreApplication::applicationDirPath());
#if defined(Q_OS_MACOS)
    return app.absoluteFilePath("../Resources/" + name);
#else
    return app.absoluteFilePath("../share/tramavelo/" + name);
#endif
}
void Workbench::fail(State state, const QString &details) {
    state_ = state;
    details_ = details;
    emit changed();
}
void Workbench::openProject(const QUrl &url) {
    if (busy() || playing()) return;
    const QFileInfo info(url.toLocalFile());
    if (!url.isLocalFile() || !info.isFile() || info.suffix().compare("json", Qt::CaseInsensitive) != 0) {
        fail(InvalidProject);
        return;
    }
    candidate_ = info.canonicalFilePath();
    launch(Inspect, Inspecting, candidate_, {"inspect", "--format", "json"});
}
void Workbench::closeProject() {
    if (busy() || playing()) return;
    if (preview_.isLocalFile()) QFile::remove(preview_.toLocalFile());
    preview_ = QUrl{}; project_.clear(); report_ = {}; frame_ = 0;
    emit projectChanged();
    exported_ = QUrl{}; progress_ = 0; progressTotal_ = 0;
    fail(Ready);
}
bool Workbench::copyExample(const QString &target) {
    const QDir source(pathFor("example"));
    if (!QFileInfo(source.filePath("project.json")).isFile()) return false;
    QDir dest(target);
    if (!dest.exists() || !dest.isEmpty(QDir::AllEntries | QDir::NoDotAndDotDot | QDir::Hidden | QDir::System)) return false;
    QDirIterator it(source.absolutePath(), QDir::Dirs | QDir::Files | QDir::NoDotAndDotDot | QDir::NoSymLinks, QDirIterator::Subdirectories);
    while (it.hasNext()) {
        it.next();
        const auto relative = source.relativeFilePath(it.filePath());
        if (it.fileInfo().isDir()) {
            if (!dest.mkpath(relative)) return false;
        } else if (!dest.mkpath(QFileInfo(relative).path()) || !QFile::copy(it.filePath(), dest.filePath(relative))) return false;
    }
    return true;
}
void Workbench::createProject(const QUrl &folder) {
    if (busy() || playing()) return;
    const auto target = QFileInfo(folder.toLocalFile()).canonicalFilePath();
    if (!folder.isLocalFile() || target.isEmpty() || !copyExample(target)) {
        fail(CopyFailed);
        return;
    }
    openProject(QUrl::fromLocalFile(QDir(target).filePath("project.json")));
}
void Workbench::openExample() {
    if (busy() || playing()) return;
    const QString base = QStandardPaths::writableLocation(QStandardPaths::AppLocalDataLocation);
    if (base.isEmpty()) { fail(CopyFailed); return; }
    const auto example = QDir(base).filePath("beacon-example");
    const auto project = QDir(example).filePath("project.json");
    if (!QFileInfo(project).isFile()) {
        if (!QDir().mkpath(example) || !copyExample(example)) { fail(CopyFailed); return; }
    }
    openProject(QUrl::fromLocalFile(project));
}
void Workbench::clearGlb() {
    if (busy()) return;
    if (sourceImage_.isLocalFile()) QFile::remove(sourceImage_.toLocalFile());
    sourceImage_ = QUrl{};
    sourceBackend_.clear();
    sourceDetails_.clear();
    sourceState_ = SourceIdle;
    emit changed();
}
void Workbench::probeVulkan() {
    if (busy() || playing()) return;
    sourceState_ = SourceProbing;
    vulkanAvailable_ = false;
    sourceDetails_.clear();
    launchEngine(DeviceProbe, QCoreApplication::applicationDirPath(), {"render-devices", "--format", "json"});
}
void Workbench::previewGlb(const QUrl &url, int frame, const QString &camera, const QString &clip, bool useVulkan) {
    if (busy() || playing()) return;
    clearGlb();
    const QFileInfo info(url.toLocalFile());
    const auto path = info.canonicalFilePath();
    if (!url.isLocalFile() || !info.isFile() || path.isEmpty() || info.suffix().compare("glb", Qt::CaseInsensitive) ||
        frame < 0 || frame > 719 || (useVulkan && !vulkanAvailable_) || !previewDir_.isValid()) {
        sourceState_ = SourceFailed;
        emit changed();
        return;
    }
    sourceAskedVulkan_ = useVulkan;
    sourceState_ = SourceRendering;
    staged_ = previewDir_.filePath(id() + ".png");
    QStringList args{"render", path, "--frame", QString::number(frame), "--size", "324x576",
        "--quality", "preview", "--threads", "1", "--format", "json", "--device",
        useVulkan ? "gpu" : "cpu", "--output", staged_};
    if (!camera.trimmed().isEmpty()) args << "--camera" << camera.trimmed();
    if (!clip.trimmed().isEmpty()) args << "--clip" << clip.trimmed();
    launchEngine(SourcePreview, info.absolutePath(), args);
}
void Workbench::seek(int target) {
    if (busy() || playing() || !hasProject() || target < 0 || target >= frames()) return;
    if (!previewDir_.isValid()) { fail(OperationFailed); return; }
    requested_ = target;
    staged_ = previewDir_.filePath(id() + ".png");
    launch(Preview, Previewing, project_, {"preview", "--frame", QString::number(target), "--output", staged_});
}
void Workbench::playPreview() {
    if (busy() || playing() || !hasProject() || fps() <= 0 || frames() < 2) return;
    playFirst_ = frame_ < frames() - 1 ? frame_ : 0;
    playCount_ = std::min(frames() - playFirst_, 4 * fps());
    playStep_ = std::max(1, (fps() + 11) / 12);
    playDir_ = std::make_unique<QTemporaryDir>();
    if (!playDir_->isValid()) { playDir_.reset(); fail(OperationFailed); return; }
    launch(Playback, Previewing, project_, {"preview-range", "--start", QString::number(playFirst_),
        "--count", QString::number(playCount_), "--step", QString::number(playStep_),
        "--output", playDir_->filePath("frames")});
}
void Workbench::watchPreview() {
    if (!playing()) return;
    const auto elapsedFrames = playbackClock_.elapsed() * fps() / 1000;
    if (elapsedFrames >= playCount_) { frame_ = playFirst_ + playCount_ - 1; stopPreview(); return; }
    const int index = static_cast<int>(elapsedFrames / playStep_);
    if (index == playIndex_) return;
    const auto filename = playDir_->filePath(QString("frames/frame-%1.png").arg(index, 6, 10, QLatin1Char('0')));
    if (!QFileInfo(filename).isFile()) { stopPreview(); return; }
    playIndex_ = index;
    frame_ = playFirst_ + index * playStep_;
    playImage_ = QUrl::fromLocalFile(filename);
    emit changed();
}
void Workbench::stopPreview() {
    if (preparingPlayback()) { cancel(); return; }
    if (!playing()) return;
    playbackTimer_.stop();
    playImage_ = QUrl{};
    playDir_.reset();
    seek(frame_);
}
void Workbench::moveClip(int clip, int to) {
    if (to < 0 || to >= clips().size() || clip == to) return;
    edit("move", clip, {"--to", QString::number(to)});
}
void Workbench::splitClip(int clip, int splitAt) {
    if (splitAt < 1) return;
    edit("split", clip, {"--at", QString::number(splitAt)});
}
void Workbench::edit(const QString &action, int clip, const QStringList &arguments) {
    if (busy() || playing() || !hasProject() || clip < 0 || clip >= clips().size()) return;
    original_ = snapshot(project_);
    if (original_.isEmpty()) { fail(InvalidProject); return; }
    staged_ = QFileInfo(project_).dir().filePath(".tramavelo-edit-" + id() + ".json");
    launch(Edit, Editing, project_, QStringList{action, "--clip", QString::number(clip), "--output", staged_} + arguments);
}
bool Workbench::createScratch(const QString &templatePath) {
    jobDir_ = templatePath.isEmpty() ? std::make_unique<QTemporaryDir>() : std::make_unique<QTemporaryDir>(templatePath);
    if (!jobDir_->isValid()) { jobDir_.reset(); return false; }
    return true;
}
void Workbench::exportMp4(const QUrl &url) {
    if (busy() || playing() || !hasProject()) return;
    const QFileInfo info(url.toLocalFile());
    const auto parent = QFileInfo(info.absolutePath()).canonicalFilePath();
    if (!url.isLocalFile() || info.suffix().compare("mp4", Qt::CaseInsensitive) != 0 || parent.isEmpty() || info.exists() || info.isSymLink()) {
        fail(InvalidOutput);
        return;
    }
#ifndef TRAMAVELO_DESKTOP_NATIVE_MEDIA
    if (mediaTool("ffmpeg").isEmpty() || mediaTool("ffprobe").isEmpty()) {
        fail(NeedsFfmpeg);
        return;
    }
#endif
    if (!createScratch(QDir(parent).filePath(".tramavelo-export-XXXXXX"))) { fail(InvalidOutput); return; }
    destination_ = QDir(parent).filePath(info.fileName());
    staged_ = jobDir_->filePath("verified.mp4");
    progress_ = 0;
    progressTotal_ = frames();
    exported_ = QUrl{};
    launch(Export, Exporting, project_, {"export", "--progress", "jsonl", "--output", staged_,
                                         "--cancel-file", jobDir_->filePath("cancel-export")});
}
void Workbench::cancel() {
    if (playing()) { stopPreview(); return; }
    if (!busy()) return;
    canceled_ = true;
    if (operation_ == Export && jobDir_) {
        QFile marker(jobDir_->filePath("cancel-export"));
        if (marker.open(QIODevice::WriteOnly)) return;
    }
    process_.kill();
}
void Workbench::launch(Operation kind, State state, const QString &input, const QStringList &arguments) {
    state_ = state;
    auto args = arguments;
    args.insert(1, input);
    args.prepend("timeline");
#ifdef TRAMAVELO_DESKTOP_NATIVE_MEDIA
    args << "--media" << "native";
#else
    args << "--media" << "ffmpeg";
#endif
    launchEngine(kind, QFileInfo(input).absolutePath(), args);
}
void Workbench::launchEngine(Operation kind, const QString &directory, const QStringList &arguments) {
    operation_ = kind;
    canceled_ = false;
    details_.clear(); stderr_.clear(); stdout_.clear(); pending_.clear();
    if (!jobDir_ && !createScratch()) { finish(false); return; }
    const QDir app(QCoreApplication::applicationDirPath());
#ifdef Q_OS_WIN
    const auto program = app.filePath("tramavelo-engine.exe");
#else
    const auto program = app.filePath("tramavelo-engine");
#endif
    QProcessEnvironment env = QProcessEnvironment::systemEnvironment();
    for (const auto *name : {"TMPDIR", "TEMP", "TMP"}) env.insert(name, jobDir_->path());
#ifndef TRAMAVELO_DESKTOP_NATIVE_MEDIA
    env.insert("TRAMAVELO_DESKTOP_MEDIA", "1");
    env.remove("TRAMAVELO_DESKTOP_FFMPEG");
    env.remove("TRAMAVELO_DESKTOP_FFPROBE");
    const QString ffmpeg = mediaTool("ffmpeg"), ffprobe = mediaTool("ffprobe");
    if (!ffmpeg.isEmpty()) env.insert("TRAMAVELO_DESKTOP_FFMPEG", ffmpeg);
    if (!ffprobe.isEmpty()) env.insert("TRAMAVELO_DESKTOP_FFPROBE", ffprobe);
#endif
    process_.setProcessEnvironment(env);
    process_.setWorkingDirectory(directory);
    process_.start(program, arguments);
    emit changed();
}
void Workbench::readProgress() {
    auto chunk = process_.readAllStandardError();
    if (operation_ != Export) { stderr_ = (stderr_ + chunk).right(maxLog); return; }
    pending_ += chunk;
    while (true) {
        const qsizetype end = pending_.indexOf('\n');
        if (end < 0) break;
        const auto line = pending_.left(end);
        pending_.remove(0, end + 1);
        const auto event = QJsonDocument::fromJson(line).object();
        if (event.value("event").toString() == "encode" && event.value("total").toInt() == progressTotal_) {
            const auto next = event.value("frames").toInt(-1);
            if (next > progress_ && next <= progressTotal_) { progress_ = next; emit changed(); }
        } else {
            stderr_ = (stderr_ + line + '\n').right(maxLog);
        }
    }
    pending_ = pending_.right(maxLog);
}
bool Workbench::publishExport() {
    if (!QFileInfo(staged_).isFile() || QFileInfo(staged_).size() <= 0) return false;
    // The engine only produces staged_ after reopen/decode verification. A same-filesystem
    // hard link publishes it without overwriting another user's independently created file.
    std::error_code error;
    std::filesystem::create_hard_link(nativePath(staged_), nativePath(destination_), error);
    if (error) { details_ = QString::fromLocal8Bit(QByteArray::fromStdString(error.message())); return false; }
    exported_ = QUrl::fromLocalFile(destination_);
    return true;
}
void Workbench::cleanJob() {
    if (!staged_.isEmpty() && QDir::isAbsolutePath(staged_) && staged_ != preview_.toLocalFile()) QFile::remove(staged_);
    staged_.clear(); original_.clear(); destination_.clear(); jobDir_.reset();
}
void Workbench::finish(bool ok) {
    if (!busy()) return;
    stdout_ += process_.readAllStandardOutput().left(maxJson - stdout_.size());
    readProgress();
    const auto completed = operation_;
    operation_ = None;
    if (completed == DeviceProbe || completed == SourcePreview) {
        const auto data = QJsonDocument::fromJson(stdout_).object();
        if (canceled_ || !ok) {
            sourceState_ = canceled_ ? SourceCancelled : SourceFailed;
            if (!canceled_) sourceDetails_ = QString::fromUtf8(stderr_).trimmed();
            if (completed == SourcePreview && sourceAskedVulkan_ && !canceled_) vulkanAvailable_ = false;
        } else if (completed == DeviceProbe) {
            vulkanAvailable_ = data.value("command").toString() == "render-devices" &&
                data.value("vulkan").isObject() && !data.value("vulkan").toObject().value("software").toBool(true);
            sourceDetails_ = data.value("reason").toString();
            sourceState_ = SourceIdle;
        } else {
            const auto rows = data.value("timings").toArray();
            const auto row = rows.isEmpty() ? QJsonObject{} : rows.first().toObject();
            const auto visibility = row.value("visibility_backend").toString();
            const auto shading = row.value("shading_backend").toString();
            const auto tiles = row.value("gpu_tiles").toInt(-1);
            if (data.value("command").toString() == "render" && rows.size() == 1 &&
                !visibility.isEmpty() && !shading.isEmpty() && tiles >= 0 && QFileInfo(staged_).isFile()) {
                sourceBackend_ = QString("%1 / %2 / %3").arg(visibility, shading).arg(tiles);
                sourceImage_ = QUrl::fromLocalFile(staged_);
                staged_.clear();
                sourceState_ = SourceReady;
            } else sourceState_ = SourceFailed;
        }
        cleanJob();
        emit changed();
        return;
    }
    if (canceled_ || !ok) {
        if (completed == Playback) playDir_.reset();
        cleanJob();
        fail(canceled_ ? Stopped : OperationFailed, canceled_ ? QString{} : QString::fromUtf8((stderr_ + pending_).right(maxLog)).trimmed());
        return;
    }
    if (completed == Inspect) {
        auto data = QJsonDocument::fromJson(stdout_).object();
        if (data.value("command").toString() != "timeline" || data.value("frames").toInt() <= 0 || data.value("fps").toInt() <= 0) {
            cleanJob(); fail(InvalidProject); return;
        }
        const bool same = candidate_ == project_;
        project_ = candidate_;
        report_ = data;
        emit projectChanged();
        const int target = same ? std::clamp(frame_, 0, frames()-1) : 0;
        if (!same && preview_.isLocalFile()) { QFile::remove(preview_.toLocalFile()); preview_ = QUrl{}; }
        exported_ = QUrl{};
        cleanJob();
        seek(target);
    } else if (completed == Preview) {
        if (!QFileInfo(staged_).isFile()) { cleanJob(); fail(OperationFailed); return; }
        if (preview_.isLocalFile()) QFile::remove(preview_.toLocalFile());
        preview_ = QUrl::fromLocalFile(staged_);
        frame_ = requested_;
        cleanJob(); fail(Ready);
    } else if (completed == Playback) {
        const auto data = QJsonDocument::fromJson(stdout_).object();
        const bool valid = data.value("command").toString() == "preview-range" &&
            data.value("first").toInt(-1) == playFirst_ && data.value("end").toInt(-1) == playFirst_ + playCount_ &&
            data.value("step").toInt(-1) == playStep_ && data.value("samples").toInt(-1) == (playCount_ + playStep_ - 1) / playStep_;
        cleanJob();
        if (!valid) { playDir_.reset(); fail(OperationFailed); return; }
        state_ = Ready;
        playIndex_ = -1;
        playbackClock_.start();
        playbackTimer_.start();
        watchPreview();
    } else if (completed == Edit) {
        if (snapshot(project_) != original_) { cleanJob(); fail(ProjectChanged); return; }
        const auto result = snapshot(staged_);
        QSaveFile file(project_);
        if (result.isEmpty() || !file.open(QIODevice::WriteOnly) || file.write(result) != result.size() || !file.commit()) {
            cleanJob(); fail(OperationFailed, file.errorString()); return;
        }
        cleanJob(); openProject(QUrl::fromLocalFile(project_));
    } else if (completed == Export) {
        const auto done = publishExport();
        cleanJob();
        fail(done ? Exported : InvalidOutput, details_);
    }
}
