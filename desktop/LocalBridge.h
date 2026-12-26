#pragma once

#include <QJsonObject>
#include <QObject>
#include <QProcess>
#include <QTemporaryDir>
#include <QTimer>
#include <QUrl>
#include <memory>

class Workbench;

class LocalBridge final : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool projectAvailable READ projectAvailable NOTIFY changed)
    Q_PROPERTY(bool active READ active NOTIFY changed)
    Q_PROPERTY(bool ready READ ready NOTIFY changed)
    Q_PROPERTY(bool mp4Available READ mp4Available CONSTANT)
    Q_PROPERTY(bool waiting READ waiting NOTIFY changed)
    Q_PROPERTY(QString status READ status NOTIFY changed)
    Q_PROPERTY(QString response READ response NOTIFY changed)
    Q_PROPERTY(QString proposedAction READ proposedAction NOTIFY changed)
    Q_PROPERTY(qint64 lastJob READ lastJob NOTIFY changed)
public:
    explicit LocalBridge(Workbench &studio);
    ~LocalBridge() override;
    bool projectAvailable() const;
    bool active() const { return process_.state() != QProcess::NotRunning; }
    bool ready() const { return ready_; }
    bool mp4Available() const {
#ifdef TRAMAVELO_DESKTOP_NATIVE_MEDIA
        return true;
#else
        return false;
#endif
    }
    bool waiting() const { return pending_ != 0 || stopping_; }
    QString status() const { return status_; }
    QString startupDiagnostic() const { return startupDiagnostic_; }
    QString response() const { return response_; }
    QString proposedAction() const { return proposed_; }
    qint64 lastJob() const { return lastJob_; }
    Q_INVOKABLE void start(const QUrl &output);
    Q_INVOKABLE void stop();
    Q_INVOKABLE bool review(const QString &raw);
    Q_INVOKABLE void clearReview();
    Q_INVOKABLE void executeReviewed();
signals:
    void changed();
private:
    void send(QJsonObject message);
    void consume();
    void report(const QString &message);
    Workbench &studio_;
    std::unique_ptr<QTemporaryDir> scratch_;
    QProcess process_;
    QTimer limit_;
    QByteArray incoming_, engineErrors_;
    QString startupDiagnostic_;
    QString status_, response_, proposed_;
    QJsonObject reviewed_;
    qint64 nextId_ = 0, pending_ = 0, lastJob_ = 0;
    bool ready_ = false, stopping_ = false;
};
