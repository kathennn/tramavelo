#pragma once

#include <QByteArray>
#include <QElapsedTimer>
#include <QJsonArray>
#include <QJsonObject>
#include <QObject>
#include <QProcess>
#include <QTemporaryDir>
#include <QTimer>
#include <QUrl>
#include <QVariantList>
#include <memory>

class Workbench final : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool busy READ busy NOTIFY changed)
    Q_PROPERTY(bool playing READ playing NOTIFY changed)
    Q_PROPERTY(bool preparingPlayback READ preparingPlayback NOTIFY changed)
    Q_PROPERTY(bool safeMode READ safeMode CONSTANT)
    Q_PROPERTY(QUrl sample2d READ sample2d CONSTANT)
    Q_PROPERTY(QUrl sample3d READ sample3d CONSTANT)
    Q_PROPERTY(QUrl sampleGlb READ sampleGlb CONSTANT)
    Q_PROPERTY(bool vulkanAvailable READ vulkanAvailable NOTIFY changed)
    Q_PROPERTY(int sourceState READ sourceState NOTIFY changed)
    Q_PROPERTY(QString sourceBackend READ sourceBackend NOTIFY changed)
    Q_PROPERTY(QString sourceDetails READ sourceDetails NOTIFY changed)
    Q_PROPERTY(QUrl sourceImage READ sourceImage NOTIFY changed)
    Q_PROPERTY(bool hasProject READ hasProject NOTIFY changed)
    Q_PROPERTY(QString projectName READ projectName NOTIFY changed)
    Q_PROPERTY(QVariantList clips READ clips NOTIFY changed)
    Q_PROPERTY(int frames READ frames NOTIFY changed)
    Q_PROPERTY(int fps READ fps NOTIFY changed)
    Q_PROPERTY(int width READ width NOTIFY changed)
    Q_PROPERTY(int height READ height NOTIFY changed)
    Q_PROPERTY(bool hasAudio READ hasAudio NOTIFY changed)
    Q_PROPERTY(bool hasCaptions READ hasCaptions NOTIFY changed)
    Q_PROPERTY(int frame READ frame NOTIFY changed)
    Q_PROPERTY(QUrl previewImage READ previewImage NOTIFY changed)
    Q_PROPERTY(int progress READ progress NOTIFY changed)
    Q_PROPERTY(int progressTotal READ progressTotal NOTIFY changed)
    Q_PROPERTY(int state READ state NOTIFY changed)
    Q_PROPERTY(QString details READ details NOTIFY changed)
    Q_PROPERTY(QUrl exportedFile READ exportedFile NOTIFY changed)
    Q_PROPERTY(QString language READ language NOTIFY languageChanged)

public:
    enum State { Ready, Inspecting, Previewing, Editing, Exporting, Exported, Stopped,
                 OperationFailed, InvalidProject, InvalidOutput, ProjectChanged, CopyFailed, NeedsFfmpeg };
    Q_ENUM(State)
    explicit Workbench(bool safeMode, QObject *parent = nullptr);
    ~Workbench() override;
    bool busy() const { return operation_ != None; }
    bool playing() const { return playbackTimer_.isActive(); }
    bool preparingPlayback() const { return operation_ == Playback; }
    bool safeMode() const { return safeMode_; }
    QUrl sample2d() const { return QUrl::fromLocalFile(pathFor("example/motion-frames/frame-000000.png")); }
    QUrl sample3d() const { return QUrl::fromLocalFile(pathFor("example/beacon-frames/frame-000006.png")); }
    QUrl sampleGlb() const { return QUrl::fromLocalFile(pathFor("example/beacon.glb")); }
    bool vulkanAvailable() const { return vulkanAvailable_; }
    int sourceState() const { return sourceState_; }
    QString sourceBackend() const { return sourceBackend_; }
    QString sourceDetails() const { return sourceDetails_; }
    QUrl sourceImage() const { return sourceImage_; }
    bool hasProject() const { return !project_.isEmpty(); }
    QString projectName() const;
    QString localProjectPath() const { return project_; }
    QVariantList clips() const { return report_.value("clips").toArray().toVariantList(); }
    int frames() const { return report_.value("frames").toInt(); }
    int fps() const { return report_.value("fps").toInt(); }
    int width() const { return report_.value("width").toInt(); }
    int height() const { return report_.value("height").toInt(); }
    bool hasAudio() const { return report_.value("audio").toBool(); }
    bool hasCaptions() const { return report_.value("captions").toBool(); }
    int frame() const { return frame_; }
    QUrl previewImage() const { return playing() && !playImage_.isEmpty() ? playImage_ : preview_; }
    int progress() const { return progress_; }
    int progressTotal() const { return progressTotal_; }
    int state() const { return state_; }
    QString details() const { return details_; }
    QUrl exportedFile() const { return exported_; }
    QString language() const { return language_; }

    Q_INVOKABLE void setLanguage(const QString &code);
    Q_INVOKABLE void openProject(const QUrl &url);
    Q_INVOKABLE void openExample();
    Q_INVOKABLE void createProject(const QUrl &folder);
    Q_INVOKABLE void closeProject();
    Q_INVOKABLE void probeVulkan();
    Q_INVOKABLE void previewGlb(const QUrl &file, int frame, const QString &camera, const QString &clip, bool useVulkan);
    Q_INVOKABLE void clearGlb();
    Q_INVOKABLE void seek(int frame);
    Q_INVOKABLE void playPreview();
    Q_INVOKABLE void stopPreview();
    Q_INVOKABLE void moveClip(int clip, int to);
    Q_INVOKABLE void splitClip(int clip, int splitAt);
    Q_INVOKABLE void exportMp4(const QUrl &url);
    Q_INVOKABLE void cancel();

signals:
    void changed();
    void projectChanged();
    void languageChanged();

private:
    enum Operation { None, Inspect, Preview, Edit, Export, DeviceProbe, SourcePreview, Playback };
    enum SourceState { SourceIdle, SourceProbing, SourceRendering, SourceReady, SourceFailed, SourceCancelled };
    void launchEngine(Operation kind, const QString &directory, const QStringList &arguments);
    void launch(Operation kind, State state, const QString &input, const QStringList &arguments);
    void finish(bool ok);
    void readProgress();
    void watchPreview();
    void fail(State state, const QString &details = {});
    void edit(const QString &action, int clip, const QStringList &arguments);
    bool copyExample(const QString &target);
    bool publishExport();
    void cleanJob();
    bool createScratch(const QString &templatePath = {});
    QString pathFor(const QString &name) const;
    QString project_, candidate_, staged_, destination_, language_;
    QByteArray original_, stdout_, stderr_, pending_;
    bool safeMode_, canceled_ = false;
    int frame_ = 0, requested_ = 0, progress_ = 0, progressTotal_ = 0;
    QJsonObject report_;
    QUrl preview_, exported_, sourceImage_, playImage_;
    QTimer playbackTimer_;
    QElapsedTimer playbackClock_;
    int playFirst_ = 0, playCount_ = 0, playStep_ = 1, playIndex_ = -1;
    std::unique_ptr<QTemporaryDir> playDir_;
    SourceState sourceState_ = SourceIdle;
    bool vulkanAvailable_ = false;
    bool sourceAskedVulkan_ = false;
    QString sourceBackend_, sourceDetails_;
    State state_ = Ready;
    Operation operation_ = None;
    QString details_;
    QProcess process_;
    QTemporaryDir previewDir_;
    std::unique_ptr<QTemporaryDir> jobDir_;
};
