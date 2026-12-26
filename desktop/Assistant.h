#pragma once

#include <QJsonObject>
#include <QNetworkAccessManager>
#include <QPointer>
#include <QString>
#include <QUrl>

class QNetworkReply;
class Workbench;

class Assistant final : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool busy READ busy NOTIFY changed)
    Q_PROPERTY(bool requestActive READ requestActive NOTIFY changed)
    Q_PROPERTY(bool keychainAvailable READ keychainAvailable CONSTANT)
    Q_PROPERTY(QString answer READ answer NOTIFY changed)
    Q_PROPERTY(QString status READ status NOTIFY changed)
    Q_PROPERTY(QString context READ context NOTIFY changed)
public:
    explicit Assistant(Workbench &studio);
    bool busy() const { return busy_; }
    bool requestActive() const;
    bool keychainAvailable() const;
    QString answer() const { return answer_; }
    QString status() const { return status_; }
    QString context() const;
    Q_INVOKABLE void storeKey(const QString &endpoint, const QString &token);
    Q_INVOKABLE void deleteKey(const QString &endpoint);
    Q_INVOKABLE void send(const QString &endpoint, const QString &model, const QString &message,
                          const QString &approvedContext, bool useStoredKey);
    Q_INVOKABLE void cancel();
    Q_INVOKABLE QString recipient(const QString &endpoint) const;
    static QUrl checkedEndpoint(const QString &value);
signals:
    void changed();
private:
    void request(const QUrl &url, const QJsonObject &payload, const QByteArray &token);
    void report(const QString &status);
    static bool isLoopback(const QUrl &url);
    static QString credentialId(const QUrl &url);
    Workbench &studio_;
    QNetworkAccessManager network_, local_;
    QPointer<QNetworkReply> reply_;
    QString answer_, status_;
    QByteArray incoming_;
    bool busy_ = false;
    quint64 generation_ = 0;
};
